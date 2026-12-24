//! The guests that witness each preview2 import: a component that imports it
//! by its WASI name, as a Guest Binary does, or an Invocation whose test
//! calls the host directly.

use wasmtime::Store;
use wasmtime::component::{Component, ComponentNamedList, Instance, Lift, Lower};

use kobako_runtime::profile::Profile;

use super::bindings::wasi::cli::environment::Host as _;
use super::bindings::wasi::filesystem::preopens::Host as _;
use super::bindings::wasi::sockets::network::{ErrorCode, IpAddressFamily};
use super::bindings::wasi::sockets::tcp_create_socket::Host as _;
use super::error::IntoAnswer;
use crate::cache::load_engine;
use crate::component;
use crate::config::Config;
use crate::invocation::Invocation;
use crate::trap::NO_TIMEOUT_EPOCH_DELTA;
use crate::wasi::Wasi;

/// The world the test guest is a component of: the WASI interfaces it
/// imports, and one export per call a test makes, each taking and
/// answering the core values its import does.
const GUEST_WIT: &str = "
    package kobako:test;

    world guest {
      import wasi:sockets/network@0.2.12;
      import wasi:sockets/instance-network@0.2.12;
      import wasi:sockets/tcp-create-socket@0.2.12;
      import wasi:sockets/udp@0.2.12;
      import wasi:sockets/udp-create-socket@0.2.12;
      import wasi:sockets/ip-name-lookup@0.2.12;
      import wasi:clocks/monotonic-clock@0.2.12;
      import wasi:io/poll@0.2.12;
      import wasi:http/types@0.2.12;
      import wasi:http/outgoing-handler@0.2.12;

      export create-ipv4: func();
      export network: func() -> s32;
      export drop-network: func(network: s32);
      export subscribe: func(duration: s64) -> s32;
      export block: func(pollable: s32);
      export poll: func(first: s32, len: s32);
      export resolve: func(network: s32, len: s32);
      export resolve-into: func(network: s32, at: s32);
      export udp-stream: func(network: s32, port: s32) -> s32;
      export send: func(outgoing: s32, at: s32, len: s32);
      export request: func() -> s32;
      export handle: func(request: s32, tag: s32, options: s32);
      export grow: func(pages: s32) -> s32;
      export peek: func(at: s32, len: s32) -> list<u8>;
      export poke: func(at: s32, bytes: list<u8>);
    }
";

/// The test guest's core module, answering through the return area at 32
/// unless an export names one, with a bump `cabi_realloc` from 4096.
const GUEST_WAT: &str = r#"
    (module
      (import "wasi:sockets/tcp-create-socket@0.2.12" "create-tcp-socket"
        (func $create (param i32 i32)))
      (import "wasi:sockets/instance-network@0.2.12" "instance-network"
        (func $network (result i32)))
      (import "wasi:sockets/network@0.2.12" "[resource-drop]network"
        (func $drop_network (param i32)))
      (import "wasi:clocks/monotonic-clock@0.2.12" "subscribe-duration"
        (func $subscribe (param i64) (result i32)))
      (import "wasi:io/poll@0.2.12" "[method]pollable.block" (func $block (param i32)))
      (import "wasi:io/poll@0.2.12" "poll" (func $poll (param i32 i32 i32)))
      (import "wasi:sockets/ip-name-lookup@0.2.12" "resolve-addresses"
        (func $resolve (param i32 i32 i32 i32)))
      (import "wasi:sockets/udp-create-socket@0.2.12" "create-udp-socket"
        (func $create_udp (param i32 i32)))
      (import "wasi:sockets/udp@0.2.12" "[method]udp-socket.start-bind"
        (func $start_bind (param i32 i32 i32 i32 i32 i32 i32 i32
                                 i32 i32 i32 i32 i32 i32 i32)))
      (import "wasi:sockets/udp@0.2.12" "[method]udp-socket.finish-bind"
        (func $finish_bind (param i32 i32)))
      (import "wasi:sockets/udp@0.2.12" "[method]udp-socket.stream"
        (func $stream (param i32 i32 i32 i32 i32 i32 i32 i32
                             i32 i32 i32 i32 i32 i32 i32)))
      (import "wasi:sockets/udp@0.2.12" "[method]outgoing-datagram-stream.send"
        (func $send (param i32 i32 i32 i32)))
      (import "wasi:http/types@0.2.12" "[constructor]fields" (func $fields (result i32)))
      (import "wasi:http/types@0.2.12" "[constructor]outgoing-request"
        (func $outgoing_request (param i32) (result i32)))
      (import "wasi:http/outgoing-handler@0.2.12" "handle"
        (func $handle (param i32 i32 i32 i32)))
      (memory (export "memory") 1)
      (global $bump (mut i32) (i32.const 4096))
      (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32)
        (global.get $bump)
        (global.set $bump (i32.add (global.get $bump) (local.get 3))))
      (func (export "create-ipv4") (call $create (i32.const 0) (i32.const 16)))
      (func (export "network") (result i32) (call $network))
      (func (export "drop-network") (param i32) (call $drop_network (local.get 0)))
      (func (export "subscribe") (param i64) (result i32) (call $subscribe (local.get 0)))
      (func (export "block") (param i32) (call $block (local.get 0)))
      (func (export "poll") (param i32 i32)
        (i32.store (i32.const 64) (local.get 0))
        (call $poll (i32.const 64) (local.get 1) (i32.const 32)))
      (func (export "resolve") (param i32 i32)
        (call $resolve (local.get 0) (i32.const 128) (local.get 1) (i32.const 32)))
      (func (export "resolve-into") (param i32 i32)
        (call $resolve (local.get 0) (i32.const 128) (i32.const 0) (local.get 1)))
      ;; An IPv4 socket bound to an ephemeral port, its streams naming
      ;; 127.0.0.1 at `port`: the outgoing one.
      (func (export "udp-stream") (param $network i32) (param $port i32) (result i32)
        (local $socket i32)
        (call $create_udp (i32.const 0) (i32.const 200))
        (local.set $socket (i32.load (i32.const 204)))
        (call $start_bind (local.get $socket) (local.get $network)
          (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0)
          (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0)
          (i32.const 200))
        (call $finish_bind (local.get $socket) (i32.const 200))
        (call $stream (local.get $socket) (i32.const 1)
          (i32.const 0) (local.get $port) (i32.const 127) (i32.const 0) (i32.const 0)
          (i32.const 1) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0) (i32.const 0)
          (i32.const 0) (i32.const 200))
        (i32.load (i32.const 208)))
      (func (export "send") (param i32 i32 i32)
        (call $send (local.get 0) (local.get 1) (local.get 2) (i32.const 32)))
      (func (export "request") (result i32) (call $outgoing_request (call $fields)))
      (func (export "handle") (param i32 i32 i32)
        (call $handle (local.get 0) (local.get 1) (local.get 2) (i32.const 32)))
      (func (export "grow") (param i32) (result i32) (memory.grow (local.get 0)))
      (func (export "peek") (param i32 i32) (result i32)
        (i32.store (i32.const 4000) (local.get 0))
        (i32.store (i32.const 4004) (local.get 1))
        (i32.const 4000))
      (func (export "poke") (param i32 i32 i32)
        (memory.copy (local.get 0) (local.get 1) (local.get 2))))
"#;

/// A guest at `profile`, holding at most `open_file_limit` files.
pub(super) fn guest(
    profile: Profile,
    open_file_limit: Option<usize>,
) -> (Store<Invocation>, Instance) {
    let mut config = Config::for_profile(profile);
    config.limits.open_file_limit = open_file_limit;
    guest_of(&config)
}

/// The guest module, instantiated over an Invocation `config` builds.
pub(super) fn guest_of(config: &Config) -> (Store<Invocation>, Instance) {
    let wasi = Wasi::for_invocation(config, &[], None).expect("WASI context must build");
    instantiate(Invocation::new(wasi))
}

/// The test guest, `GUEST_WAT` made a component of `GUEST_WIT`'s world,
/// compiled once.
fn guest_component() -> Component {
    static GUEST: std::sync::LazyLock<Component> = std::sync::LazyLock::new(compile_guest);
    GUEST.clone()
}

fn compile_guest() -> Component {
    let deps = concat!(env!("CARGO_MANIFEST_DIR"), "/wit/deps");
    let mut resolve = wit_parser::Resolve::default();
    // Each package depends only on those before it.
    for package in [
        "io",
        "clocks",
        "random",
        "filesystem",
        "sockets",
        "cli",
        "http",
    ] {
        resolve
            .push_file(format!("{deps}/{package}.wit"))
            .expect("the vendored WIT parses");
    }
    let package = resolve
        .push_str("guest.wit", GUEST_WIT)
        .expect("the test world parses");
    let world = resolve
        .select_world(&[package], Some("guest"))
        .expect("the test world is named");
    let mut module = wat::parse_str(GUEST_WAT).expect("the guest module parses");
    wit_component::embed_component_metadata(
        &mut module,
        &resolve,
        world,
        wit_component::StringEncoding::UTF8,
        false,
    )
    .expect("the test world embeds");
    let binary = wit_component::ComponentEncoder::default()
        .validate(true)
        .module(&module)
        .and_then(|encoder| encoder.encode())
        .unwrap_or_else(|err| panic!("the guest module must make a component: {err:#}"));
    Component::new(load_engine().expect("the engine builds"), binary)
        .expect("the guest component compiles")
}

/// The guest component, instantiated over `invocation`.
pub(super) fn instantiate(invocation: Invocation) -> (Store<Invocation>, Instance) {
    let engine = load_engine().expect("shared engine must be constructible");
    let mut store = invocation.into_store(engine).expect("the Store must open");
    store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
    let instance = component::linker()
        .expect("host imports must link")
        .instantiate(&mut store, &guest_component())
        .expect("every WASI import the guest names must link");
    (store, instance)
}

/// The guest's `name` export called with `params`, `_` spelled `-`.
pub(super) fn call<P, R>(
    store: &mut Store<Invocation>,
    instance: &Instance,
    name: &str,
    params: P,
) -> wasmtime::Result<R>
where
    P: ComponentNamedList + Lower + Send + Sync,
    R: ComponentNamedList + Lift + Send + Sync,
{
    instance
        .get_typed_func::<P, R>(&mut *store, &name.replace('_', "-"))
        .expect("the guest exports each call")
        .call(&mut *store, params)
}

pub(super) fn read(
    store: &mut Store<Invocation>,
    instance: &Instance,
    at: usize,
    len: usize,
) -> Vec<u8> {
    let at = i32::try_from(at).expect("an address");
    let len = i32::try_from(len).expect("a length");
    call::<(i32, i32), (Vec<u8>,)>(store, instance, "peek", (at, len))
        .expect("the guest's memory reads")
        .0
}

pub(super) fn write(store: &mut Store<Invocation>, instance: &Instance, at: usize, bytes: &[u8]) {
    let at = i32::try_from(at).expect("an address");
    call::<(i32, &[u8]), ()>(store, instance, "poke", (at, bytes))
        .expect("the guest's memory takes the bytes");
}

/// The guest's memory size in bytes, after growing it by `pages`.
pub(super) fn grow(store: &mut Store<Invocation>, instance: &Instance, pages: i32) -> usize {
    let (before,) =
        call::<(i32,), (i32,)>(store, instance, "grow", (pages,)).expect("the memory grows");
    usize::try_from(before + pages).expect("a size") * 65536
}

/// An invocation at `profile` whose guest calls the host directly.
pub(super) fn invocation(profile: Profile) -> Invocation {
    let wasi = Wasi::for_invocation(&Config::for_profile(profile), &[], None)
        .expect("WASI context must build");
    Invocation::new(wasi)
}

/// Assert that a guest at `profile` finds no preopened directory, no
/// environment variable, and no socket it can make.
fn assert_grants_no_ambient_resource(profile: Profile) {
    let mut guest = invocation(profile);
    let preopens = guest.get_directories().expect("the preopens answer").len();
    let environment = guest.get_environment().expect("the environment answers");
    let socket = guest
        .create_tcp_socket(IpAddressFamily::Ipv4)
        .into_answer()
        .expect("create-tcp-socket answers the guest");
    assert!(
        preopens == 0 && environment.is_empty() && matches!(socket, Err(ErrorCode::AccessDenied)),
        "a {profile:?} guest must find no directory in wasi:filesystem/preopens, no variable \
         in wasi:cli/environment, and create-tcp-socket with no Grant answering \
         access-denied; got {preopens} preopens and {environment:?}"
    );
}

// @behavior RT-067
#[test]
fn hermetic_grants_no_ambient_resource() {
    assert_grants_no_ambient_resource(Profile::Hermetic);
}

// @behavior RT-067
#[test]
fn permissive_grants_no_ambient_resource() {
    assert_grants_no_ambient_resource(Profile::Permissive);
}

// @behavior RT-456
#[test]
fn a_guest_built_against_an_earlier_wasi_0_2_links() {
    let engine = load_engine().expect("shared engine must be constructible");
    let earlier = Component::new(
        engine,
        r#"(component
          (import "wasi:random/random@0.2.0" (instance $random
            (export "get-random-u64" (func (result u64)))))
          (core func $draw (canon lower (func $random "get-random-u64")))
          (core module $m
            (import "random" "draw" (func $draw (result i64)))
            (func (export "draw") (result i64) (call $draw)))
          (core instance $i (instantiate $m
            (with "random" (instance (export "draw" (func $draw))))))
          (func (export "draw") (result u64) (canon lift (core func $i "draw"))))"#,
    )
    .expect("the earlier guest compiles");
    let wasi = Wasi::for_invocation(&Config::for_profile(Profile::Hermetic), &[], None)
        .expect("WASI context must build");
    let mut store = Invocation::new(wasi)
        .into_store(engine)
        .expect("the Store must open");
    store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
    let drawn = component::linker()
        .expect("host imports must link")
        .instantiate(&mut store, &earlier)
        .and_then(|instance| {
            instance
                .get_typed_func::<(), (u64,)>(&mut store, "draw")?
                .call(&mut store, ())
        })
        .map(|(drawn,)| drawn);
    assert_eq!(
        drawn.map_err(|err| format!("{err:#}")),
        Ok(0),
        "a guest importing wasi:random/random@0.2.0 must link to the host's WASI 0.2 and \
         draw a hermetic run's constant stream"
    );
}

// @behavior RT-457
#[test]
fn a_guest_links_any_stable_function_of_an_offered_interface() {
    let engine = load_engine().expect("shared engine must be constructible");
    let server = Component::new(
        engine,
        r#"(component
          (import "wasi:http/types@0.2.12" (instance $types
            (export "fields" (type $fields (sub resource)))
            (export "outgoing-response" (type $response (sub resource)))
            (export "[constructor]fields" (func (result (own $fields))))
            (export "[constructor]outgoing-response"
              (func (param "headers" (own $fields)) (result (own $response))))))
          (core func $fields (canon lower (func $types "[constructor]fields")))
          (core func $response (canon lower (func $types "[constructor]outgoing-response")))
          (core module $m
            (import "http" "fields" (func $fields (result i32)))
            (import "http" "response" (func $response (param i32) (result i32)))
            (func (export "respond") (drop (call $response (call $fields)))))
          (core instance $i (instantiate $m
            (with "http" (instance
              (export "fields" (func $fields))
              (export "response" (func $response))))))
          (func (export "respond") (canon lift (core func $i "respond"))))"#,
    )
    .expect("the server guest compiles");
    let unstable = Component::new(
        engine,
        r#"(component
          (import "wasi:clocks/wall-clock@0.2.12" (instance $wall
            (type $record (record (field "seconds" u64) (field "nanoseconds" u32)))
            (export "datetime" (type (eq $record)))))
          (alias export $wall "datetime" (type $datetime))
          (import "wasi:clocks/timezone@0.2.12" (instance
            (export "datetime" (type $local (eq $datetime)))
            (export "utc-offset" (func (param "when" $local) (result s32))))))"#,
    )
    .expect("the unstable guest compiles");
    let wasi = Wasi::for_invocation(&Config::for_profile(Profile::Hermetic), &[], None)
        .expect("WASI context must build");
    let mut store = Invocation::new(wasi)
        .into_store(engine)
        .expect("the Store must open");
    store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
    let linker = component::linker().expect("host imports must link");
    let served = linker
        .instantiate(&mut store, &server)
        .map_err(|err| format!("link: {err:#}"))
        .and_then(|instance| {
            instance
                .get_typed_func::<(), ()>(&mut store, "respond")
                .and_then(|respond| respond.call(&mut store, ()))
                .map_err(|err| format!("{err:#}"))
        });
    let unlinked = linker.instantiate(&mut store, &unstable).is_err();
    assert_eq!(
        (
            served.is_err_and(|err| !err.starts_with("link: ")
                && err.contains("does not offer outgoing-response")),
            unlinked,
        ),
        (true, true),
        "a guest importing an HTTP server's function must link and trap naming it when \
         called, and one importing the @unstable wasi:clocks/timezone must fail to link"
    );
}
