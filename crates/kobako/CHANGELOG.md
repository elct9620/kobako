# Changelog

## [0.28.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.27.0...kobako-sdk-v0.28.0) (2027-01-02)


### ⚠ BREAKING CHANGES

* `kobako_runtime::egress::Refused` is `RewriteError`, `kobako_runtime::snapshot::Snapshot::unstarted` is `from_outcome`, and `kobako_transport::envelope::preamble::Flag::unsupported` is `unsupported_panic`.
* **runtime:** on Windows, `ChildPipes`, `host_pipe_reader`, and `host_pipe_writer` refuse a guest's end opened for synchronous I/O alone, as `std::io::pipe` opens one. `filesystem::child_pipe` makes one they take. The gem and the Rust SDK make their own pipes and are unaffected.

### Features

* record why a guest's network access was refused ([#234](https://github.com/elct9620/kobako/issues/234)) ([5cd437f](https://github.com/elct9620/kobako/commit/5cd437f7db2d9389a2a480feafc0183d54d3b1bf))


### Bug Fixes

* glob and read headers at any depth, and read malformed responses as CRuby does ([#212](https://github.com/elct9620/kobako/issues/212)) ([b8e076f](https://github.com/elct9620/kobako/commit/b8e076fc65d2b76bf7a358f6492c9070fd41f987))
* **observability:** record a failed Service call by its public class ([#232](https://github.com/elct9620/kobako/issues/232)) ([168fffc](https://github.com/elct9620/kobako/commit/168fffc672246fe7bef72ba1f13f6081a2eab5a5))
* **runtime:** wait on a host pipe through the reactor on Windows too ([#217](https://github.com/elct9620/kobako/issues/217)) ([1608689](https://github.com/elct9620/kobako/commit/16086899dd55b553f8491aa01b66edecc944f861))
* **trace:** keep a full span name from crowding out the others ([#236](https://github.com/elct9620/kobako/issues/236)) ([086ad00](https://github.com/elct9620/kobako/commit/086ad00c9c846e023af17bc1bcaba5de1bce0731))


### Code Refactoring

* name the host's values for what they are ([#254](https://github.com/elct9620/kobako/issues/254)) ([afadf88](https://github.com/elct9620/kobako/commit/afadf886bf7c239ca796c657419a8690ff70cd94))

## [0.27.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.26.0...kobako-sdk-v0.27.0) (2026-12-28)


### ⚠ BREAKING CHANGES

* `Regexp.new` raises `ArgumentError` for `timeout:`, which made the pattern ignore case before.
* an HTTP rule raises for a method of `*`, and for a path starting with neither / nor a wildcard segment, or holding a query, a fragment, or a `**` amid a segment; it matched nothing before. So does a :tcp or :udp endpoint given rules, an endpoint whose address carries an IPv4 one in a prefix shorter than 96, and a credential with an empty placeholder or in a header the guest may not set. In the SDK, egress::replace answers a Result.
* an egress endpoint raises for a `*` other than alone or as its first label, and for a NAT64 or IPv4-compatible address; it matched nothing before. A guest payload whose map keys are large arrays or maps may pass the value budget. A Kernel writer over a $stdout or $stderr with no `write` raises TypeError, and `p` writes its newline in a `write` of its own.
* a regexp group that calls itself by \g<...>, directly or through another, raises RegexpError as it compiles, where it matched with wrong captures.
* a guest of one's own builds on beni 0.32, where `TypedData::mark_carriers` is `register_classes` and `ArenaScope::keep` is `escape`.
* `kobako::YieldError::Failure` and `Fault` gain a public `seq` field, so a pattern or a literal naming every field must add it or `..`, and `kobako_runtime::yielder::Yielder::yield_to_block` answers a `YieldAnswer` holding the `YieldReply`.
* every crate needs Rust 1.100 or later.
* **runtime:** a third-party Filesystem or Wasm Driver loses FileOperations::fallocate, File::fallocate, File::setfl, File::is_append, File::is_nonblock, and OpenHow::nonblock, and Kiocb::nonblock is renamed Kiocb::nowait. Ask for one read that does not wait with File::read_nowait, and poll before a write.
* in kobako-transport, `CallReply`'s ok value defaults to `OkMessage` and `CallReply::encode` takes the reply by value; build an answer from bytes with `OkMessage::from(&bytes[..])`. `Outcome::decode` and `YieldReply::decode` take the message as `Vec<u8>`, and both default their value to `OkValue`, which derefs to the value's bytes. kobako-core's `proxy::dispatch` and kobako-mruby's `dispatch` take a `CallMessage` in place of a target, a method and a payload, and `PayloadCodec::encode_call_arguments` takes the message to write after. In kobako-runtime, `Runtime::invoke` takes a `&SealedPreamble` in place of a `&Preamble`, `Entry::Eval` and `Entry::Run` carry a `DowncallMessage` built with `Entry::eval` and `Entry::run` with no lifetime, and `Yielder::yield_to_block` takes the yield's `DowncallMessage` in place of a frame and its arguments. In kobako, `Receiver::call` returns `Result<OkMessage, Fault>`, `Yielder::call_payload` returns an `OkValue`, the `RunPayload::from_fn` builder takes the message and returns it, and `RunPayload::from_bytes` takes `impl Into<Cow<'a, [u8]>>`. The gem's Ruby interface is unchanged.
* In a script, a write past stdout_limit or stderr_limit raises Errno::EPIPE, so a run that does not rescue it ends with Kobako::SandboxError instead of answering its value. A file opened past open_file_limit raises Errno::EIO where it raised Errno::EMFILE, and a close the Filesystem refuses no longer raises. A socket read the peer reset raises Errno::EIO where it raised Errno::ECONNRESET, and setting TCP_NODELAY no longer raises ENOPROTOOPT. kobako-core, kobako-io, and kobako-baker build for wasm32-wasip2 alone; a guest shell exports `cm32p2||wizer-initialize` in place of `wizer.initialize`. kobako_runtime::endpoint::verify_abi_version and kobako_transport::abi::DOWNCALL_EXPORT are removed. GuestInstance loses `memory` and `realloc`; GuestInstance::downcall takes `request: &[u8]` and answers `Vec<u8>`, failing with endpoint::DowncallError. endpoint::handle takes the request as `Result<Vec<u8>, String>` and endpoint::hand_preamble its Preamble bytes, each with a closure that hands the answer to the guest; endpoint::write_request is gone, and endpoint::read_outcome and endpoint::read_compile_reply decode bytes. An engine lowers and lifts each list over its own memory, reporting endpoint::WriteError and endpoint::ReadError. Capture::new is replaced by Capture::of, which reads a pipe's kept bytes and its overflow mark.

### Features

* move the Guest Binary and Wasm Driver to WASI 0.2 ([#171](https://github.com/elct9620/kobako/issues/171)) ([f1da403](https://github.com/elct9620/kobako/commit/f1da4033d4b9eb9895fe9831618983998d18cffc))
* **runtime:** run WASI commands in a Sandbox ([#174](https://github.com/elct9620/kobako/issues/174)) ([4a4a991](https://github.com/elct9620/kobako/commit/4a4a991c027c47415d7f6661f05e52ea097067cb))


### Bug Fixes

* crashes, leaks, and regexp answers found before v0.37.0 ([#197](https://github.com/elct9620/kobako/issues/197)) ([2b614eb](https://github.com/elct9620/kobako/commit/2b614eb272d28e88a5b38a77c9e97bfa0abc7d1c))
* end fork waits and request bodies that hung, and keep a block's exception the guest's own ([#186](https://github.com/elct9620/kobako/issues/186)) ([ab84845](https://github.com/elct9620/kobako/commit/ab84845f4d53aaff14231a05842663d7ff6fcce7))
* end hung request bodies, forks and piped outputs, and keep each yield's exit ([#185](https://github.com/elct9620/kobako/issues/185)) ([0a1aaf3](https://github.com/elct9620/kobako/commit/0a1aaf364c320f38f05325d585efeeb038d98cd8))
* end runs whose Fiber never comes back, and never read a failure as the end ([#191](https://github.com/elct9620/kobako/issues/191)) ([5dcaed6](https://github.com/elct9620/kobako/commit/5dcaed6510942fab7d3ba2e58d4bba96e3722b26))
* end waits that hung beside a handler or a finalizer, and read a reset server's response whole ([#188](https://github.com/elct9620/kobako/issues/188)) ([0f8bccc](https://github.com/elct9620/kobako/commit/0f8bccc94fb51f728b0284a1df73473f066f5b93))
* lost Overlay writes, denials that matched nothing, and regexp answers found before v0.37.0 ([#198](https://github.com/elct9620/kobako/issues/198)) ([63227f3](https://github.com/elct9620/kobako/commit/63227f300272edd77f16fd58760d673adedfb12d))
* runs a script could crash or stall, writes an Overlay lost, and denials that missed, before v0.37.0 ([#201](https://github.com/elct9620/kobako/issues/201)) ([a134ca4](https://github.com/elct9620/kobako/commit/a134ca43ed5094271e0c972d2b2ffe9d11dbcefc))
* settle the findings of the v0.37.0 release review ([#178](https://github.com/elct9620/kobako/issues/178)) ([f97bc04](https://github.com/elct9620/kobako/commit/f97bc04f28c095eb0c1ef7b6ec7fa476b674af1d))
* work a guest could stretch, results a run could lose, and rules that matched nothing, before v0.37.0 ([#200](https://github.com/elct9620/kobako/issues/200)) ([ccf1920](https://github.com/elct9620/kobako/commit/ccf1920fb92245e48869a422064f414ab102046f))


### Performance Improvements

* carry large payloads through the seams without extra copies ([#173](https://github.com/elct9620/kobako/issues/173)) ([a97c3f3](https://github.com/elct9620/kobako/commit/a97c3f3b12594cb40f69f4069f7da14b164f5108))


### Code Refactoring

* **runtime:** drop what no guest can reach before v0.37.0 ([#175](https://github.com/elct9620/kobako/issues/175)) ([678e17d](https://github.com/elct9620/kobako/commit/678e17dc4de2dbef63b61f1bbaf19cb08591ebf3))

## [0.26.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.25.0...kobako-sdk-v0.26.0) (2026-12-17)


### ⚠ BREAKING CHANGES

* **transport:** Call::encode, Call::decode, Run::encode, and Run::decode are no longer public. Encode an `Upcall::Call(call)` or a
* **transport:** Call, Downcall, Upcall, CallReply, YieldReply, CompileReply, Outcome, Run, Unsupported, and Preamble `encode` now return `Result<Vec<u8>, EncodeError>` instead of `Vec<u8>`. A Frontend or Guest of its own propagates the error, or maps it to the failure it gives a message past the message cap.

### Features

* **trace:** keep a run's content when a sandbox asks for it ([be82a84](https://github.com/elct9620/kobako/commit/be82a84ff01b61c33f13f5edae67d132473ac14f))


### Bug Fixes

* **transport:** refuse a length its u32 prefix cannot name, rather than cut it short ([a292517](https://github.com/elct9620/kobako/commit/a292517f79277ab39c6050d65afe25eb563c9bcb))


### Code Refactoring

* **transport:** write a Call and a Run into the message that carries them ([7e6f9c0](https://github.com/elct9620/kobako/commit/7e6f9c0464844ad3d38d217e0ff293b7e775f83b))

## [0.25.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.24.0...kobako-sdk-v0.25.0) (2026-12-11)


### ⚠ BREAKING CHANGES

* **sdk:** name a process stream's setting Stdio, as std does

### Features

* **sandbox:** answer a guest's own exit as its status ([ba4bfe4](https://github.com/elct9620/kobako/commit/ba4bfe4a2ee3645f8d8d99f54cefd0922ca81bf7))
* **sandbox:** name the verb that ran an invocation on its Execution ([93c90a1](https://github.com/elct9620/kobako/commit/93c90a1718ef7f321bbf8c6678e8f3ac7193d3b7))
* **sdk:** run the guest as a process through Sandbox::open ([561941f](https://github.com/elct9620/kobako/commit/561941f726222823730d8bb5d813d293cb3697e6))


### Bug Fixes

* **guest:** fail a process the memory budget stops as eval fails ([250b7ef](https://github.com/elct9620/kobako/commit/250b7ef2823f25ec043a1e8ae6db75f2bd9a71ca))
* **sandbox:** refuse a process argument holding a NUL byte ([c79c87f](https://github.com/elct9620/kobako/commit/c79c87f9c0d03ccb34f820852c7de74dba29bfa8))


### Code Refactoring

* **sdk:** name a process stream's setting Stdio, as std does ([3e2584e](https://github.com/elct9620/kobako/commit/3e2584e6f9f8f65700b74e4048af4080f433e58a))

## [0.24.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.23.1...kobako-sdk-v0.24.0) (2026-12-08)


### ⚠ BREAKING CHANGES

* **runtime:** kobako_runtime::net::Backends is gone. Where a Host App set `config.network = Backends::new(stack, resolver)` on kobako_wasmtime::Config, or `options.network = …` on kobako::Options, it sets `config.stack = stack` and `config.resolver = resolver`. Backends' default is `Arc::new(HostInet)` in each field, which the defaults already hold.
* **network:** the outbound grant is spelled egress, with no alias. kobako::network becomes kobako::egress; Sandbox and Context's network and network_with become egress and egress_with.

### Code Refactoring

* **network:** name the guest's outbound grant egress ([1f45462](https://github.com/elct9620/kobako/commit/1f45462167b77adead7474fe62a07dea4126dba4))
* **runtime:** take the network stack and the resolver as two fields, dropping Backends ([684ba4c](https://github.com/elct9620/kobako/commit/684ba4cf9ac4f94f3659827d5b19d55f450cfe9c))

## [0.23.1](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.23.0...kobako-sdk-v0.23.1) (2026-12-07)


### Miscellaneous Chores

* **kobako-sdk:** Synchronize kobako crates versions

## [0.23.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.22.0...kobako-sdk-v0.23.0) (2026-12-06)


### ⚠ BREAKING CHANGES

* **codec:** `kobako::msgpack::Value` is the SDK's own type, with the same variants, rather than a re-export of `kobako_codec::msgpack::Value`, and `kobako::msgpack::Arguments` joins it; both implement the codec's `Encode` and `Decode`, so `kobako_codec::msgpack::to_vec` and `from_slice` encode and decode them.
* **kobako:** `Handles::alloc` fails with `HandleExhaustedError` instead of `Fault`. `?` inside `Receiver::call` keeps working, since `Fault` converts from `HandleExhaustedError`; code that mapped the `Fault` itself converts with `Fault::from` first.

### Features

* **kobako:** let a host's own Codec report what the bundled one does ([dc68ad5](https://github.com/elct9620/kobako/commit/dc68ad532920629fb0230a13dda8ed3acd964b74))
* **kobako:** record sampled runs on the Rust SDK's Execution ([ed31f29](https://github.com/elct9620/kobako/commit/ed31f29dee425435897ca4f71c304ee362d6ec40))
* **runtime:** give a guest's spans a room of their own in a run's record ([b7d3f9a](https://github.com/elct9620/kobako/commit/b7d3f9a217728acd6e324dfc8dd3c70e1499c571))
* **runtime:** give each run a Recorder its tracepoints write to ([5b3a73e](https://github.com/elct9620/kobako/commit/5b3a73ed2e8d78c69b619357116b15e09438d879))
* **runtime:** record each Service call and its yields as spans ([34f09b6](https://github.com/elct9620/kobako/commit/34f09b6d5bd2e3bab2341192a6844fc1df299324))
* **sandbox:** cap the time a guest runs apart from its whole run ([311c453](https://github.com/elct9620/kobako/commit/311c4538918b7fa1282f9ddfb94525ea7775f367))
* **sandbox:** name a guest span by its label in OpenTelemetry ([3a47519](https://github.com/elct9620/kobako/commit/3a47519ab4a2bf0b6cc96b93568b43ce820f90d3))
* **sandbox:** report a run's cpu time and the delays it waited on ([e5a3625](https://github.com/elct9620/kobako/commit/e5a3625083491d3d222dd9378794d56cb458690c))
* **sdk:** re-export the key an event's payload is carried under ([b30c0a9](https://github.com/elct9620/kobako/commit/b30c0a934b5f0393a5a19714eccde372e95c7b74))


### Bug Fixes

* **codec:** bound what an overlay reserves for a list or a map by a mebibyte ([72364c1](https://github.com/elct9620/kobako/commit/72364c1c89d518e738460880986d4d7bcbfd8434))
* **observability:** close a Service call that ends the run with what ended it ([e8b51b9](https://github.com/elct9620/kobako/commit/e8b51b976e9543835a9842c9de501a4886132195))
* **observability:** close a Service's call with the failure an oversized answer meets ([8e3eaee](https://github.com/elct9620/kobako/commit/8e3eaee1965dd62486fb2a0d035dbc13ecac28f4))
* **observability:** close a Service's yield with how the guest's block ended ([244d9c4](https://github.com/elct9620/kobako/commit/244d9c442ac40e00802b666fd39bb3b7cee4406a))
* **observability:** close a yield with the failure its block's oversized answer meets ([81177fa](https://github.com/elct9620/kobako/commit/81177fa66086595b20b057ef86aef6cde4cdd751))
* **observability:** close a yielding Service's call with the trap its block ended the run with ([bba6aef](https://github.com/elct9620/kobako/commit/bba6aef0a7d4310e94fe32148012dc5ebfbb5e5a))
* **observability:** close an unsupported run's root with the error it raises ([297ca31](https://github.com/elct9620/kobako/commit/297ca317ded7f3d4a740f3240776fe137252d9de))
* **observability:** close the guest's span with how its run ended ([4324fcd](https://github.com/elct9620/kobako/commit/4324fcdeb7d99fff0d70dfea52d428061919079d))
* **observability:** count a guest exit kept only in part as dropped ([fcd1e8f](https://github.com/elct9620/kobako/commit/fcd1e8f152ade6ab284f36ab7fff39d89fce7fa1))
* **observability:** count a guest exit's left-out fields on its span ([c853c67](https://github.com/elct9620/kobako/commit/c853c67faa8e72e76dc5959c533e893f5bcce9fe))
* **observability:** record a yield's trap on a Rust Service's call only when the Service fails with it ([07ac252](https://github.com/elct9620/kobako/commit/07ac252c1ade2dbdd738b637f3d38b6ffb195151))
* **observability:** record a yield's trap on a Rust Service's call only when the Service propagates it ([8a9b2bb](https://github.com/elct9620/kobako/commit/8a9b2bb9d6ceb72f29e8f0ae54ad4c8a0c8c81d5))
* **runtime:** keep the host's reason for a run it ends ([2fc391c](https://github.com/elct9620/kobako/commit/2fc391c4fe49b0d318a837aece084ccda432f26a))


### Code Refactoring

* **codec:** hand each decoded value to an overlay's Visitor ([c977a86](https://github.com/elct9620/kobako/commit/c977a8640c0758bba6332908d606f06aa6836478))
* **codec:** let each endpoint own the value tree it builds ([5e40425](https://github.com/elct9620/kobako/commit/5e40425da286dc2daadfc1201ea2d4520479ce5e))
* **codec:** let Encode and Decode work through the codec's Encoder and Decoder ([5a139bb](https://github.com/elct9620/kobako/commit/5a139bb59e807a33df740d75586fec8127238800))
* **observability:** name the record's parts as their precedents do ([b64da7b](https://github.com/elct9620/kobako/commit/b64da7b0ebfc5f04c3388dc81a2fbd670a303942))

## [0.22.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.21.0...kobako-sdk-v0.22.0) (2026-11-27)


### ⚠ BREAKING CHANGES

* **sdk:** Handles::alloc refuses the 1,000,001st Handle of an invocation with an internal fault instead of going on to `2**31 - 1`.
* **codec:** kobako-runtime drops Limits::value_budget; read kobako_codec::msgpack::codec::MAX_PAYLOAD_VALUES instead. A Sandbox whose memory_limit is above 4 MiB or None, or one built with_runtime, no longer accepts a guest payload of more than 262144 values.
* **runtime:** `Limits::default().open_file_limit` is `Some(16)` instead of `Some(1024)`; set `open_file_limit` for an invocation that holds more at once.
* **filesystem:** an Overlay directory over N Bind Layers takes N of an invocation's `open_file_limit`; raise the limit by the Layers each held directory spans.
* **vfs:** a FileOperations implementing iterate_shared must also return true from has_iterate_shared, or its listings answer NotADirectory.
* **sandbox:** `Kobako::Pool` and `Kobako::PoolTimeoutError` are removed. Share one `Kobako::Sandbox` across Threads instead; a Host App that needs a bound on concurrent runs or a checkout timeout keeps one of its own, such as a `Thread::SizedQueue` or the `connection_pool` gem.

### Features

* **sandbox:** remove Kobako::Pool, as Threads share one Sandbox ([f06ee29](https://github.com/elct9620/kobako/commit/f06ee2968231d1fb69334e46a878c42f161520ac))
* **wasmtime:** let a forked child on macOS run Sandboxes on any Thread ([a78375a](https://github.com/elct9620/kobako/commit/a78375a440614eb14dee722365702bb3bab5a23c))


### Bug Fixes

* **codec:** hold every guest payload to the Codec's own 262144 values ([1eee6ec](https://github.com/elct9620/kobako/commit/1eee6ecaf578687e9785753afa475d269d3fa750))
* **filesystem:** charge each host directory an Overlay holds to the caller ([437ada0](https://github.com/elct9620/kobako/commit/437ada00b268cf793cee8e7fadee1067dd0a4bf7))
* **runtime:** default an invocation's open files to 16 ([c091b90](https://github.com/elct9620/kobako/commit/c091b90f2590e4a4746e482cd6d8e8c45e58bc5d))
* **sdk:** compile a Sandbox's snippets outside its registry lock ([023f647](https://github.com/elct9620/kobako/commit/023f6470b8036f89b444e461128d6dfc84b0e9f1))
* **sdk:** hold one invocation's Handle table to 1,000,000 entries ([1d9377f](https://github.com/elct9620/kobako/commit/1d9377fc56ca799d6c5e589a80a22f4fc55f805a))
* **vfs:** refuse a listing of a file without iterate_shared before locking it ([34eb327](https://github.com/elct9620/kobako/commit/34eb3273cd537ccbd2b7a3592ece38da79d60d2f))

## [0.21.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.20.0...kobako-sdk-v0.21.0) (2026-11-18)


### ⚠ BREAKING CHANGES

* **transport:** kobako_transport::envelope::Reply is CallReply.
* **transport:** call Driver::from_file in place of Driver::new; Origin::from_name answers `Option<Origin>`.
* **guest:** call Kobako::handle_id_of, Kobako::backtrace_of, Kobako::from_mrb_unchecked, kobako_core::abi::cabi_realloc, and Arguments::decode_with_value_budget, and match InstallError::AlreadyDefined, in place of the earlier names.
* **runtime:** match SetupError::GuestBinaryNotFound in place of SetupError::ModuleNotBuilt.
* **sdk:** write Backend { path, lifetime: Lifetime::Static(..) } in place of Backend { path, provider: Provider::Static(..) }.
* **sdk:** Sandbox::mount_with_policy and Context::mount_with_policy take (at, filesystem, access, policy); pass Access::ReadWrite for the previous read-write mount.
* **sdk:** an implementation of Receiver or ValueReceiver overrides responds_to_guest in place of respond_to_guest.
* **kobako:** Error::Argument is a struct variant, Error::Argument { kind, message }, instead of Error::Argument(String). Match Error::Argument { message, .. } where the message was matched, and Error::Argument { kind: ArgumentKind::Taken, .. } to tell one mistake from another; a match on ArgumentKind keeps a wildcard arm.
* **sdk:** `kobako::Options` and `kobako_wasmtime::Config` read and set every cap through `limits`: write `options.limits.timeout = …` where `options.timeout = …` was written, and likewise for `setup_timeout`, `memory_limit`, `stdout_limit`, `stderr_limit`, `open_file_limit`, `open_connection_limit`, and `connection_limit`.
* **sdk:** `RunPayload::bytes`, `RunPayload::build`, and `RunPayload::values` are now `RunPayload::from_bytes`, `RunPayload::from_fn`, and `RunPayload::from_values`, taking the same arguments.
* **runtime:** `kobako_runtime::FilesystemError`, `kobako_runtime::vfs::FilesystemError`, and `kobako_runtime::filesystem::FilesystemError` are now `kobako_runtime::Errno`, also reachable as `kobako::Errno`. Rename the type in a Filesystem or security module; its variants are unchanged.

### Features

* bound a guest's connections per Sandbox, per run, and per process ([7a4f869](https://github.com/elct9620/kobako/commit/7a4f8692cbc788a23c582b90112cd0275739d496))
* **kobako:** name which mistake an Error::Argument refused ([43dfd57](https://github.com/elct9620/kobako/commit/43dfd5711a8250075524fa9f1fc003102e928c76))
* **network:** route and refuse a Mock's dials by protocol, UDP included ([9e8b44d](https://github.com/elct9620/kobako/commit/9e8b44d425db205fe0bb2faccca0782acf1e1b4e))
* **runtime:** make a Filesystem from its kind without wrapping it first ([e7eb8a0](https://github.com/elct9620/kobako/commit/e7eb8a00a37794226edce2aa7f1bdcab2ef6790b))
* **sdk:** let a Rust mount with a policy keep the access it is given ([3d10278](https://github.com/elct9620/kobako/commit/3d102786f481d1e832c262b05e62616da4f8be28))
* **sdk:** take the network's backends from Options ([5b5b5d2](https://github.com/elct9620/kobako/commit/5b5b5d2b437eed5df83c8476ba4ff5eea178ea9f))
* **transport:** spell once the form of a name a guest interns ([95c10bc](https://github.com/elct9620/kobako/commit/95c10bcf7180fc0e5ef432a9935ce3f856c75c9f))


### Bug Fixes

* **codec:** charge a map's NaN keys for the comparisons they cost a host ([62eead4](https://github.com/elct9620/kobako/commit/62eead43663705a16e78e00740ed73e79a3be76f))
* **guest:** say a guest supports no block, as the glossary words an Unsupported ([3aa9a78](https://github.com/elct9620/kobako/commit/3aa9a7844780ba095fa2d197c3ab1a163a33dce6))
* **network:** answer an endpoint the ruleset refuses as the Host App's argument ([1c6d710](https://github.com/elct9620/kobako/commit/1c6d710855495f874761eef1933f51c93a7a62b0))
* **network:** read a Mock's names with the URL host parser ([a170e19](https://github.com/elct9620/kobako/commit/a170e197a85a1f7ca1dd6d00d62cb7dfa33b39b7))
* **runtime:** refuse a cap of zero in one place both frontends ask ([aef531e](https://github.com/elct9620/kobako/commit/aef531eda4f2b32bc4748b0d09b98058331af3b6))
* **sdk:** answer an unsupported yield a Receiver propagates on runtime ([ed84c1e](https://github.com/elct9620/kobako/commit/ed84c1e4910e94d25ebf90d9742c08f133cc1f74))
* **sdk:** refuse a run argument carrying a Handle the Host App wrote ([c094a9b](https://github.com/elct9620/kobako/commit/c094a9b137d8090b137f4cd12210ee23d28cfc73))
* **security:** make no Cred for a Mount that stands nowhere ([c2c6190](https://github.com/elct9620/kobako/commit/c2c619095eb452d19be1aab65941b7cb86b339dd))
* **transport:** route a Ruby dispatch before reading its arguments ([10c7635](https://github.com/elct9620/kobako/commit/10c76356d106ccd8f2da615075de93170b21a086))


### Code Refactoring

* **guest:** name the guest seams a Guest author calls by Rust's and the ABI's words ([f36c91d](https://github.com/elct9620/kobako/commit/f36c91db8bda69b5812a7982b6260b3a7d66abd6))
* **runtime:** name the errno type Errno at the crate root ([f608e31](https://github.com/elct9620/kobako/commit/f608e31e81d1be9ddc6bb2fc8f6a26e5acafced4))
* **runtime:** name the missing Guest Binary's setup failure after what is missing ([732b8be](https://github.com/elct9620/kobako/commit/732b8bece8e796bd36d5e350b623c5ab8db28349))
* **sdk:** ask a Receiver whether it responds to the guest in the third person ([f897fc2](https://github.com/elct9620/kobako/commit/f897fc2a537bf221672ee24d64cd670fda9759dd))
* **sdk:** hold a Sandbox's caps as the runtime's Limits ([9730d6a](https://github.com/elct9620/kobako/commit/9730d6a73fec595c2b75ac8981aeb655937045df))
* **sdk:** name how long an Extension backend's object lives Lifetime ([110ba8a](https://github.com/elct9620/kobako/commit/110ba8ae08aa42054ff42abd9265e28144220224))
* **sdk:** name RunPayload's constructors with from_ ([6e95532](https://github.com/elct9620/kobako/commit/6e955327f6e9d7c29641f89ac2b1edb58ed24993))
* **transport:** load a Driver from its file, and read an origin as a lookup that may miss ([4ec8d79](https://github.com/elct9620/kobako/commit/4ec8d792ddf14bb21cfd36437b64b2389ee6df89))
* **transport:** name a Call's reply CallReply beside YieldReply and CompileReply ([f34063e](https://github.com/elct9620/kobako/commit/f34063ee94edb723800b4a0670cf912aa1a445e0))

## [0.20.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.19.0...kobako-sdk-v0.20.0) (2026-11-07)


### ⚠ BREAKING CHANGES

* **runtime:** spell each file type as Linux's FT_* names it
* **runtime:** name what a path reports Kstat, as Linux's struct kstat
* **runtime:** build an open's flags once and hand them to do_file_open
* **runtime:** kobako_runtime::filesystem::Access moved to kobako_runtime::mount::Access. kobako::Access and kobako_runtime::Access are unchanged.
* **runtime:** a mount's block or Policy no longer allows writing beneath a read-only Mount, and access defaults to read. Pass access: :read_write in Ruby, or Access::ReadWrite in Rust, where the block should decide about changes. A change beneath a read-only Mount answers EROFS without asking it.
* **runtime:** File::metadata and File::set_len are gone from what an open file answers. Implement InodeOperations::getattr and setattr, answering from what the file holds where the entry must still answer once its name is gone.
* **runtime:** File::read_at is FileOperations::read_iter, and File::write_at and File::append are FileOperations::write_iter, which take a Kiocb for the offset. A write finding Kiocb::append set lands at the end and answers Unsupported if it cannot take that as one step; each moves Kiocb::pos past what it took.
* **runtime:** the File trait is FileOperations. Rename it where a Filesystem implements it.
* **runtime:** the Filesystem trait is InodeOperations, whatever earlier notes call it. Each entry answers through its own: a lookup returns a Lookup, whose Inode holds them, and an operation an entry lacks answers None.
* Inode::stored_name is replaced by Inode::lookup, which the runtime asks before keeping a name's dentry. A rename that changes only a name's case on a host folding case leaves it as it was, as a rename of an entry onto itself does.
* Inode::rename takes the source, the target directory, and the target, without a Rename; Rename and Rename::check are removed. A Filesystem written in Ruby answers rename(from, to) instead of rename(from, to, directory:).
* a Filesystem is the instance a Mount places, made with Filesystem::new from its root Inode. Mount::new, the Rust Sandbox's and Context's mount and mount_with_policy, and Overlay::layer take one, and Mount::filesystem returns it.
* Kobako::Filesystem::Memory is Kobako::Filesystem::Tmpfs with size: and nr_inodes: in place of limit: and inodes:, and Kobako::Filesystem::Directory is Kobako::Filesystem::Bind. In Rust, Memory is Tmpfs with with_size, with_nr_inodes, and DEFAULT_SIZE; Directory is Bind; and the Filesystem trait is Inode.
* the Filesystem trait's open, open_dir, symlink_metadata, stored_name, read_link, create_dir, remove_dir, remove_file, and rename take a &Dentry instead of a name; open_dir_nofollow is now open_dir, and metadata() has no default. The kobako crate re-exports Dentry.
* the Filesystem trait's metadata(path) is removed; metadata() reports the directory itself and defaults to what symlink_metadata answers for the empty path.
* the Filesystem trait's open_dir is removed; open_dir_nofollow opens a directory by name and refuses a link.
* Mount::new, and the Rust Sandbox's and Context's mount and mount_with_policy, take a shared instance made from the Filesystem instead of the Filesystem itself.
* the Filesystem trait's canonicalize_beneath and for_policy are removed and read_link is added; a Filesystem holding no links answers read_link with InvalidInput. The Mount's for_invocation is removed, and a Directory no longer has a mode following no link.
* the Filesystem trait's hold_directory and the Hold type are removed; a directory a Filesystem opens holds what it needs open itself. Beneath a Policy, a directory opened on a Filesystem that reports no inode number now answers ENOENT.
* **runtime:** a Filesystem implementation answers open_dir, open_dir_nofollow, entries and stored_name in place of read_dir and stored_path, and its rename takes the target directory before the target path.
* Kobako::Filesystem::Temporary and the Rust Temporary are removed; mount a Memory, and mount a new one through the Context where each run should start empty. A Filesystem implementation drops its for_invocation method.

### Features

* ask a Filesystem about a directory itself, never through a link ([5881b87](https://github.com/elct9620/kobako/commit/5881b87d8e06cdabd12fe958c65f5bc67b24375d))
* check what a rename moves in the VFS, as Linux does ([dd5e267](https://github.com/elct9620/kobako/commit/dd5e267b7d3f09591864575ce8b16aaf2f703a07))
* hand a Filesystem the dentry the VFS made for each name ([5a2f85a](https://github.com/elct9620/kobako/commit/5a2f85a030918f329b98874af843385ea5ba12a8))
* hand every invocation the Filesystem its Mount holds ([17bb576](https://github.com/elct9620/kobako/commit/17bb576803f8366a073993efa17df788949f8a69))
* key each dentry by the name its directory stores, as Linux's d_add_ci ([fc0267b](https://github.com/elct9620/kobako/commit/fc0267b9df310482842e0695d0350b7dc7f3a65f))
* let a mount sit inside another, as a Docker volume does ([39c843f](https://github.com/elct9620/kobako/commit/39c843f8c7b63c93433ebffd84ed46f8097e9f49))
* let no Filesystem follow a link to open a directory ([79a6a0b](https://github.com/elct9620/kobako/commit/79a6a0bbec78e273f218e863e2c22a3bb960b4de))
* mount a Filesystem instance whose Mounts share what moves ([bead3f8](https://github.com/elct9620/kobako/commit/bead3f84ebd9f4a8b240afc52aa7e0967a3a400a))
* name the Filesystems kobako ships after the Linux ones they mirror ([4fb367b](https://github.com/elct9620/kobako/commit/4fb367beefedf89ee424ff32b33837c000760f4b))
* name the instance a Mount places a Filesystem ([50ca78e](https://github.com/elct9620/kobako/commit/50ca78e405e3cd567095b49c77d3b26b2d104c57))
* **runtime:** answer every Filesystem call from a directory handle ([5a4376c](https://github.com/elct9620/kobako/commit/5a4376c6a8d3ede3272f8d6393ab27589f733eeb))
* **runtime:** ask a Filesystem whether a held dentry still names its entry ([13f56a4](https://github.com/elct9620/kobako/commit/13f56a40bd9622ba15ee6b34dc93393c92b3e270))
* walk a guest path one name at a time and follow links there ([2e57fdc](https://github.com/elct9620/kobako/commit/2e57fdc11c5cbeb00697e9b287f59c15f0c91e2d))


### Bug Fixes

* keep an opened directory's identity through the directory itself ([28ee9e0](https://github.com/elct9620/kobako/commit/28ee9e003a30fb9159ff3f6c47dce2da25586eb2))
* **runtime:** ask an entry about itself however a guest reached it, as fstat and ftruncate do ([1166426](https://github.com/elct9620/kobako/commit/1166426d3f4bc27d9c2d0d3a8f2b7f1a6a23f59e))
* **runtime:** build an open's flags once and hand them to do_file_open ([6672734](https://github.com/elct9620/kobako/commit/6672734fc42af8c2040402c8ed2b14d562c31328))
* **runtime:** let a Policy only refuse more than a Mount's access allows ([f1502b5](https://github.com/elct9620/kobako/commit/f1502b522bcb9d8fc8fffd29a7714b5d777bb793))
* **runtime:** list a directory as its Filesystem says, through dir_emit ([c7447a1](https://github.com/elct9620/kobako/commit/c7447a137a5237b2e071ba6500fddd736abe5092))
* **runtime:** name a listing's dots as Linux's drivers do ([ef26d61](https://github.com/elct9620/kobako/commit/ef26d61318ad3f489f5d1379db690854d46a2900))
* **runtime:** name in filesystem every type a Filesystem's operations take ([0cd4a9d](https://github.com/elct9620/kobako/commit/0cd4a9d9c90fd24ad40bd58448c57c8444111e30))


### Code Refactoring

* **runtime:** hang each entry's operations on its inode, as Linux does ([e21470b](https://github.com/elct9620/kobako/commit/e21470b625255eb85b4b5ff868872f2db5a7967e))
* **runtime:** land each read and write through a Kiocb, as read_iter and write_iter ([bc35dfd](https://github.com/elct9620/kobako/commit/bc35dfd13085b6aee517748996647bd7083cdbc8))
* **runtime:** let the mount layer own what a Guest may do beneath a Mount ([0dcde21](https://github.com/elct9620/kobako/commit/0dcde2143d7935a8e4b205bb03d664974af7edfb))
* **runtime:** name what a path reports Kstat, as Linux's struct kstat ([0f43bed](https://github.com/elct9620/kobako/commit/0f43bed4242c2236e02c88d00470d1d31180219e))
* **runtime:** name what an open file answers as Linux's file_operations ([ca835e9](https://github.com/elct9620/kobako/commit/ca835e99b821845bcfa56648ff7336c67242bbd7))
* **runtime:** spell each file type as Linux's FT_* names it ([796fac4](https://github.com/elct9620/kobako/commit/796fac412cae9c70b6f80e7f33946fe960ed520e))

## [0.19.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.18.0...kobako-sdk-v0.19.0) (2026-10-26)


### ⚠ BREAKING CHANGES

* **sdk:** a struct literal, including one ending in `..Options::default()`, no longer builds Options; assign each field after `Options::default()` instead.
* **wasmtime:** a struct literal no longer builds the wasmtime driver's Config outside its crate; start from `Config::default()` and assign each field.
* **runtime:** a struct literal no longer builds OpenOptions, Metadata, DirEntry, Snapshot, Capture, or Usage outside kobako-runtime; use their `new` or `Default` and assign each field.
* kobako-codec renames `Decoder::at_end` to `is_at_end`, `Decoder::read_only_value` to `read_sole_value`, and `Decoder::with_value_limit` to `with_value_budget`; the kobako crate renames `handles::Detached` to `handles::DetachedHandles`.
* a guest payload holding more than memory_limit / 16 values is refused where it used to decode.
* the Guest ABI is version 5, so a Guest Binary built against version 4 is refused at Sandbox construction until rebuilt. In kobako-transport, Reply gains a Break arm and YieldReply::Break carries no payload. The Yielder trait of kobako-runtime gains frame and takes the frame in yield_to_block; the Guest trait of kobako-core and the MrbGuest trait of kobako-mruby take the frame in yield_to_block; Downcall::Yield carries frame and args.
* **guest:** a Service or Extension backend bound at the path File fails its first invocation, naming the segment the Guest Binary now defines.
* **runtime:** the Runtime trait's invoke takes the invocation's Grants as a fourth argument, so every engine implementing it must accept them.
* Sandbox#bind and the Rust SDK's bind raise ArgumentError for a path whose first segment is Kobako, where a path such as Kobako::KV used to bind.

### Features

* **guest:** ship File in the default Guest Binary over the filesystem Grants ([535527b](https://github.com/elct9620/kobako/commit/535527b2c6beb82fe37758df62c3804ce5c7191a)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* let a block's break or return unwind a Service as a plain method ([4e9eca0](https://github.com/elct9620/kobako/commit/4e9eca05f1647c8b6409fc00d08317b431c0c648))
* let a Host App bound how long a Guest Binary takes to be set up ([2addab0](https://github.com/elct9620/kobako/commit/2addab002550539e3ebb24bdd599dd424c2dc3d9))
* **runtime:** hand each invocation its Grants and let an engine declare the kinds it supports ([cba90ee](https://github.com/elct9620/kobako/commit/cba90eed09c8afcb23080cef1c9cbb3650648472)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **runtime:** let the records a Filesystem or an engine builds gain fields ([c0ef88d](https://github.com/elct9620/kobako/commit/c0ef88d0b6df16d651e4c49226e41667307d772f))
* **runtime:** refuse a Mount at a path that is no absolute guest path ([a525758](https://github.com/elct9620/kobako/commit/a5257589f9d831b9a3b6d1952df6e5c8469630e1))
* **sdk:** carry open_file_limit through the Rust SDK's Options ([6393f50](https://github.com/elct9620/kobako/commit/6393f50cec496a316e2c181f2913f2fd36a4495b))
* **sdk:** hand a Host App the whole filesystem vocabulary as kobako::filesystem ([3998574](https://github.com/elct9620/kobako/commit/3998574fcc3eb5c1b9a58d657c9d6ebda7aa4914))
* **sdk:** let Options gain a cap without breaking a Host App ([1eb8fa3](https://github.com/elct9620/kobako/commit/1eb8fa312ccf89bb5ca17f39bde51ae57e2350ce))
* **sdk:** mount a Filesystem on a Sandbox and replace it per invocation ([0067973](https://github.com/elct9620/kobako/commit/00679736cd1e4aad1c1475a021b2338c8cd2de43)), closes [#78](https://github.com/elct9620/kobako/issues/78)
* **wasmtime:** let Config gain a cap without breaking a frontend ([55d8093](https://github.com/elct9620/kobako/commit/55d80933b958bab67f1b94deb7633272dc56f972))


### Bug Fixes

* append through a Filesystem's file only in one step ([0509ca7](https://github.com/elct9620/kobako/commit/0509ca70d2d5a832303973ba0f7280be0731fd3d))
* follow no link swapped in after a Policy judges a path ([ed93213](https://github.com/elct9620/kobako/commit/ed9321303dd45e113fc413e99e1240118cc4bbe4))
* keep a link within the directory a descriptor opened ([952dd05](https://github.com/elct9620/kobako/commit/952dd0556969683f44798da94f9fc7a17c1f6d55))
* refuse a guest payload holding more values than the memory cap allows ([51999f2](https://github.com/elct9620/kobako/commit/51999f2833a9c37e8fe43004f6b6568665a4fa0b))
* refuse a Service path under the Kobako namespace when it is bound ([5a83c14](https://github.com/elct9620/kobako/commit/5a83c145118abec8065d3846e2c73e51f9491757))
* run a stored block as the block of the Call that carried it ([bf33dc1](https://github.com/elct9620/kobako/commit/bf33dc1fd40c83498c6c12b0be52b3a835a144cf))
* **runtime:** make every Filesystem answer the methods that keep a guarantee ([00f5af6](https://github.com/elct9620/kobako/commit/00f5af63f34ac7722249746d0b0eb566da618803))
* **sdk:** give a Sandbox 4 MiB of guest memory by default ([85d6001](https://github.com/elct9620/kobako/commit/85d6001146436aa4acd5219129fe531ebf76e6e5))
* **sdk:** run the block again when a receiver yields after a break ([1f2b41f](https://github.com/elct9620/kobako/commit/1f2b41f5b22fd62b043cd512e297947029d3360b))


### Code Refactoring

* name the value budget and decoder queries by the conventions ([918f748](https://github.com/elct9620/kobako/commit/918f7488dea13d27def92dca9e31128d90856f1c))

## [0.18.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.17.0...kobako-sdk-v0.18.0) (2026-10-13)


### ⚠ BREAKING CHANGES

* the kobako and kobako-wasmtime crates declare a minimum supported Rust version of 1.96.
* **transport:** the stdin layout a Guest Binary reads changed within ABI 4. kobako_transport::envelope::Frames is replaced by Preamble, which is #[non_exhaustive] and built from Default; Bindings and Snippets no longer have their own decode and encode. Guest::eval and Guest::run, MrbGuest::eval and MrbGuest::run, and Runtime::invoke take a Preamble in place of Frames. kobako_core re-exports Preamble and Flag in place of Frames.
* **transport:** the ABI version is 4, so a Guest Binary built for ABI 3 is refused at Sandbox construction. kobako_core::export_guest! emits __kobako_downcall in place of __kobako_eval, __kobako_run, __kobako_yield_to_block and __kobako_take_outcome, and the host import is __kobako_upcall. kobako_core::abi::{take_outcome, write_outcome, write_reply, decode_run} are replaced by serve and answer, and the frames module is no longer public. Reply, YieldReply and Outcome gain an Unsupported arm and take their tags from the shared registry, and kobako_core::DispatchError and kobako::YieldError gain an Unsupported arm. A yield to a guest without block support raises Kobako::UnsupportedError at the Service's yield instead of failing the invocation as a trap.
* **runtime:** Runtime::invoke takes &kobako_transport::envelope::Frames in place of kobako_runtime::Frames, whose byte fields are gone. Guest::eval and Guest::run (and their MrbGuest flows) receive the decoded Frames, eval also its source; kobako_core::frames::read_frame is replaced by read_eval_frames and read_frames.
* **runtime:** kobako_runtime::snapshot::Completion::Outcome holds a decoded kobako_transport::envelope::Outcome instead of Vec<u8>; an engine decodes the result itself and reports an unframed one as Completion::Trap.
* **runtime:** kobako_runtime::runtime::Entry::Run holds { entrypoint: &str, payload: Vec<u8> } instead of { envelope: &[u8] }; a frontend passes the fields, and an engine encodes the Run envelope itself.
* **runtime:** kobako_runtime::yielder::Yielder::yield_to_block returns Result<YieldReply, Trap> instead of the encoded bytes; an engine implementing it decodes the reply itself.
* **sdk:** give Options::default() the caps the Ruby frontend defaults to

### Features

* compile the Rust SDK's preloaded source once at the seal ([cebe7a9](https://github.com/elct9620/kobako/commit/cebe7a918aebe6a6cf3ba4b57356a3a5db2ccf33)), closes [#75](https://github.com/elct9620/kobako/issues/75)
* let a Host App set the flags a Guest Binary may switch on ([9bee4cc](https://github.com/elct9620/kobako/commit/9bee4cc899623c3b4112db5719adbae5df93b2f9))
* **transport:** carry each operation as a tag on one channel per direction ([c7d574b](https://github.com/elct9620/kobako/commit/c7d574b59a42e58632f2bdc46cc9a8e4c7ac6121)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **transport:** set an invocation up from a Preamble of tagged records ([84d4498](https://github.com/elct9620/kobako/commit/84d4498464f94d7312f26931ddd4ec43894a6654))


### Bug Fixes

* keep a compile's bytecode only when the Preamble still fits it ([765db08](https://github.com/elct9620/kobako/commit/765db08ad31c8f5163794c7e144355f3237af93b))
* name the operation a Guest Binary answers as unsupported ([1027884](https://github.com/elct9620/kobako/commit/1027884ace67519dc37736bd4e87952c17222f5d)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* refuse a constant name longer than the guest can intern ([2a3237f](https://github.com/elct9620/kobako/commit/2a3237fa7bb7b7fdbbde05487ba0d5c4a8fdc33b))
* **sdk:** give Options::default() the caps the Ruby frontend defaults to ([af36434](https://github.com/elct9620/kobako/commit/af364348345e8e6dfe9c383facea388f3e12f8c0))
* **sdk:** seal the registry however its compile ends, and skip it for an unmet dependency ([a84e8ff](https://github.com/elct9620/kobako/commit/a84e8ff280c2fcff32c7650838d4b17daed3007c))
* stop telling callers to discard a Sandbox over an unframeable outcome ([f7938e9](https://github.com/elct9620/kobako/commit/f7938e9887b9cdccf611b56be28dc3385a6cef00))
* word an unwritable Service answer as the gem does and an empty Reply as a Reply ([200beb5](https://github.com/elct9620/kobako/commit/200beb5f472118061ee3897f489190ca090b92a8))


### Code Refactoring

* **runtime:** hand a frontend the decoded Outcome ([0da6aac](https://github.com/elct9620/kobako/commit/0da6aac0f7943d694a5a4ab9439b2d6c527ae1b0)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** hand a frontend the decoded Yield Reply ([e80ab54](https://github.com/elct9620/kobako/commit/e80ab54e36c2a80b0f746c675f85bd1238fd4331)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** let the ABI endpoints frame and read the Frames ([dea069a](https://github.com/elct9620/kobako/commit/dea069ac49a59c12a6f7102ed3cf2925f316cbff)), closes [#73](https://github.com/elct9620/kobako/issues/73)
* **runtime:** let the engine frame a run's entrypoint and payload ([62f9c94](https://github.com/elct9620/kobako/commit/62f9c9407ff3ce690723625bea075fa49d2dda47)), closes [#73](https://github.com/elct9620/kobako/issues/73)


### Build System

* declare the Rust 1.96 floor wasmtime 49 sets ([f49a2df](https://github.com/elct9620/kobako/commit/f49a2df88fa51d3b0eecb619cab1e98d79bb4245))

## [0.17.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.16.0...kobako-sdk-v0.17.0) (2026-09-20)


### Miscellaneous Chores

* **kobako-sdk:** Synchronize kobako crates versions

## [0.16.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.15.0...kobako-sdk-v0.16.0) (2026-09-15)


### ⚠ BREAKING CHANGES

* **sdk:** a receiver that propagates the refusal of a yield argument the host cannot write — for this schema, one nesting past the wire's bound — now answers as a Service failure (the runtime category) rather than an internal failure, so the guest sees the Service's exception and the Host App a Service failure. A receiver matching the refusal must match YieldError::Refused instead of YieldError::Aborted.

### Bug Fixes

* **sdk:** answer a refused yield argument as the receiver's own failure ([7e69b09](https://github.com/elct9620/kobako/commit/7e69b09ef09c0e4e7a238ad7738ec2762dbb1c26))

## [0.15.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.14.0...kobako-sdk-v0.15.0) (2026-09-13)


### Features

* **spec:** account for every boundary and isolation behavior ([226a563](https://github.com/elct9620/kobako/commit/226a5637350f3561e93b56d2acc5571c75447fb6))
* **spec:** account for every registration and Extension behavior ([8750cba](https://github.com/elct9620/kobako/commit/8750cbae0901d8f1e4b6a22b90a70cc5bc6fff79))
* **spec:** account for every yield, runtime, and pool behavior ([29a7824](https://github.com/elct9620/kobako/commit/29a7824abcaa539b451d4b38a0bb6a2876c32f75))
* **spec:** bring the Rust frontend under the behaviors it answers ([b62243f](https://github.com/elct9620/kobako/commit/b62243f68b338fd219136d60c9cf760d0be03fc0))


### Bug Fixes

* **sdk:** refuse a Service path that is already a name ([8362f46](https://github.com/elct9620/kobako/commit/8362f46d80791baab23c86996d42bb80b9a2186a))
* **spec:** claim the scenario each test actually witnesses ([ab92e8b](https://github.com/elct9620/kobako/commit/ab92e8b9f5948f16fb86e517b9501598d76e4b89))

## [0.14.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.13.1...kobako-sdk-v0.14.0) (2026-08-06)


### Features

* **transport:** let a guest block's exception continue as itself ([c8b1de7](https://github.com/elct9620/kobako/commit/c8b1de7154336fab8fa20c0d7a5b3baaad11d551))
* **transport:** separate a failed exchange from a failed Service ([fb92515](https://github.com/elct9620/kobako/commit/fb92515fc76ffebbb8491b525d53b1725cf97dd0))

## [0.13.1](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.13.0...kobako-sdk-v0.13.1) (2026-07-30)


### Miscellaneous Chores

* **kobako-sdk:** Synchronize kobako crates versions

## [0.13.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.12.0...kobako-sdk-v0.13.0) (2026-07-29)


### ⚠ BREAKING CHANGES

* **transport:** let every envelope spell its success arm the same way
* **spec:** separate what a name promises from what the wire promises
* **sdk:** keep the root to what every build of this crate has
* **sdk:** make the wasm engine something a host can actually take out
* **wasmtime:** put every cap in one struct, named the way the field is read
* **runtime:** give the engine contract names an implementer can write
* **transport:** name the core envelope's types after what they carry
* **sdk:** name a yield's arguments the way every other position does
* **sdk:** let the schema spell a Handle and stop there
* **sdk:** bind the object, not the wrapper it needs
* **sdk:** give the bundled schema a module instead of 36 gates
* **sdk:** reach a result's host object without a schema
* **sdk:** let a run verb take whichever payload it is handed
* **sdk:** make the payload codec an optional dependency
* **sdk:** let a yield carry the bytes the block wrote
* **sdk:** hand out Handle ids rather than one schema's spelling
* **sdk:** attribute an invocation without reading its payload
* **wire:** carry a Reply's fault arm on the envelope
* **wire:** route every tier through the one envelope
* **sdk:** let each type say what it is, not where it came from
* **wire:** give the fault concept one name on both sides of the boundary
* **outcome:** raise an unresolved entrypoint as its own error carrying the names it could have been
* **outcome:** keep a Panic's attribution when its diagnostics are unreadable
* **wire:** carry the Outcome over the core envelope
* **wire:** carry the Yield Reply over the core envelope
* **wire:** carry the Run envelope over the core envelope
* **wire:** carry the invocation frames over the core envelope
* **sdk:** make Receiver payload-opaque and add the Value adapter
* **wire:** carry dispatch over the core envelope with an opaque payload

### Features

* **outcome:** keep a Panic's attribution when its diagnostics are unreadable ([8accd40](https://github.com/elct9620/kobako/commit/8accd404c9d9155f19fa0458d7e0650b5d587eb1))
* **outcome:** raise an unresolved entrypoint as its own error carrying the names it could have been ([05b4125](https://github.com/elct9620/kobako/commit/05b41257ca8d4bcb90d6759c6cc7b20582af0661))
* **sdk:** let a host bring its own wasm engine ([70c2475](https://github.com/elct9620/kobako/commit/70c24759ef4cd5785bd1418a6f8d199620f59e2b))
* **sdk:** let a host encode its own `run` payload ([9c459ec](https://github.com/elct9620/kobako/commit/9c459ece49f5c57532c34fd284cfb94ed7261b06))
* **sdk:** let a Receiver be answered outside an invocation ([d59966a](https://github.com/elct9620/kobako/commit/d59966a33370cead6ac4f2b9266454b0fdd47a31))
* **sdk:** let a run verb take whichever payload it is handed ([0050271](https://github.com/elct9620/kobako/commit/0050271bd3c3ce63b7fb1a3e657b2a4c8aaffb6c))
* **sdk:** make Receiver payload-opaque and add the Value adapter ([6eb210e](https://github.com/elct9620/kobako/commit/6eb210ed165f401799aea4faba1f2fb6f79dffa5))
* **sdk:** make the payload codec an optional dependency ([0c7da71](https://github.com/elct9620/kobako/commit/0c7da71bfc0b138a316c9612b23b2944684d652e))
* **sdk:** make the wasm engine something a host can actually take out ([c9f8de6](https://github.com/elct9620/kobako/commit/c9f8de662e6dcd31c8444d9424b1a87ca144f1a6))
* **sdk:** reach a result's host object without a schema ([a0a2c56](https://github.com/elct9620/kobako/commit/a0a2c56ca5efe8daded876cdcfb8cf0ec8dd4e77))
* **wire:** carry a Reply's fault arm on the envelope ([0bce850](https://github.com/elct9620/kobako/commit/0bce850b3416696e92ae6ee12c353c4c21c8e583))
* **wire:** carry dispatch over the core envelope with an opaque payload ([556104b](https://github.com/elct9620/kobako/commit/556104bf86fdf481b5368b70af83eb0add4b2708))
* **wire:** carry the invocation frames over the core envelope ([b6f266a](https://github.com/elct9620/kobako/commit/b6f266a310ff723a1868cff745763d91c0603a5e))
* **wire:** carry the Outcome over the core envelope ([3fa338e](https://github.com/elct9620/kobako/commit/3fa338e4e03b16c4f25f903f1d45f672ab1d015d))
* **wire:** carry the Run envelope over the core envelope ([d7c46ab](https://github.com/elct9620/kobako/commit/d7c46ab64e382f5226c780b39c8bb66ee12213ac))
* **wire:** carry the Yield Reply over the core envelope ([0db7261](https://github.com/elct9620/kobako/commit/0db726189adbc369e32b569cd191861dbba17302))


### Bug Fixes

* **ext:** name the Panic attribution tuple and drop two lint carries ([ab24625](https://github.com/elct9620/kobako/commit/ab24625233c3559c9b3c737182d6614a4e03926b))
* **release:** drop the version from a dev-dependency nothing rewrites ([524e536](https://github.com/elct9620/kobako/commit/524e5365448fedb101571a11de546dddebbfbcb6))


### Documentation

* **spec:** separate what a name promises from what the wire promises ([545bfbd](https://github.com/elct9620/kobako/commit/545bfbd59834bab6d564850d9adafa892cbae005))


### Code Refactoring

* **runtime:** give the engine contract names an implementer can write ([0a41491](https://github.com/elct9620/kobako/commit/0a41491360cf17def8245c0758679e92572b990f))
* **sdk:** attribute an invocation without reading its payload ([70d22d0](https://github.com/elct9620/kobako/commit/70d22d01c79034d3d3011e95af5839d6eea654c8))
* **sdk:** bind the object, not the wrapper it needs ([3baa62c](https://github.com/elct9620/kobako/commit/3baa62cd3f1ae43d429288cfe47f245341fb8eec))
* **sdk:** give the bundled schema a module instead of 36 gates ([b432431](https://github.com/elct9620/kobako/commit/b4324314e8f4343e283d0ce351f7dfaceab6301d))
* **sdk:** hand out Handle ids rather than one schema's spelling ([85b5e9c](https://github.com/elct9620/kobako/commit/85b5e9c3725df4190ebad8ef8b4445ff4f85ab4e))
* **sdk:** keep the root to what every build of this crate has ([7f93096](https://github.com/elct9620/kobako/commit/7f93096d4371e7e7f70f3b31301fad3a3198184a))
* **sdk:** let a yield carry the bytes the block wrote ([d5382d5](https://github.com/elct9620/kobako/commit/d5382d557ee3f840518ef3c9d909b87f3c2acf64))
* **sdk:** let each type say what it is, not where it came from ([d942083](https://github.com/elct9620/kobako/commit/d94208363b1b10f3c34ba22ef96e77fbf33361e5))
* **sdk:** let the schema spell a Handle and stop there ([f48684e](https://github.com/elct9620/kobako/commit/f48684e9e5cd526aeb53335120564ea835042fc1))
* **sdk:** name a yield's arguments the way every other position does ([8eeba6c](https://github.com/elct9620/kobako/commit/8eeba6c781186d7256ee0e282a1fc301cdd4e4f6))
* **transport:** let every envelope spell its success arm the same way ([df595e0](https://github.com/elct9620/kobako/commit/df595e08097af9e3e0a0c5ed52a4a6f854eb21dc))
* **transport:** name the core envelope's types after what they carry ([b44de65](https://github.com/elct9620/kobako/commit/b44de6502953826c567d4ef8a594561479f50c1d))
* **wasmtime:** put every cap in one struct, named the way the field is read ([3f57860](https://github.com/elct9620/kobako/commit/3f578608b044d1ade0ae35231266cf3c9e517c02))
* **wire:** give the fault concept one name on both sides of the boundary ([564798a](https://github.com/elct9620/kobako/commit/564798a9662f547f665530a75d99c73051a79d86))
* **wire:** route every tier through the one envelope ([c5cd33a](https://github.com/elct9620/kobako/commit/c5cd33a5346f49857fa6e1f45c9cf9b9bea0ff77))

## [0.12.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.11.0...kobako-sdk-v0.12.0) (2026-07-24)


### Features

* **kobako:** declare fillable Service paths in the Rust SDK ([0cdbeb0](https://github.com/elct9620/kobako/commit/0cdbeb00bd58edfbe94b2c7620d9b2e8dd5f0e6a))
* **kobako:** drive concurrent evals through Arc&lt;Sandbox&gt; ([615e806](https://github.com/elct9620/kobako/commit/615e80659fe9104fae837500e1402bd15d48410a))
* **kobako:** give #run a Context override closure via run_with ([b4d9756](https://github.com/elct9620/kobako/commit/b4d975632aa9ed1db1ff5dc8abaebfdfd854cd8e))
* **kobako:** give an Extension backend the fillable third kind ([c95dc1d](https://github.com/elct9620/kobako/commit/c95dc1db201b527074042db0c702d9d2201ae212))
* **kobako:** override declared paths per invocation with eval_with ([840ef3e](https://github.com/elct9620/kobako/commit/840ef3e94739544b31f889f81e806a1a03029b35))
* **kobako:** return an Execution from eval and run ([5caaa51](https://github.com/elct9620/kobako/commit/5caaa513a328a17ad148a49b1c6238ed78add6da))


### Bug Fixes

* **extension:** re-assert dependencies after a failed seal ([72839ba](https://github.com/elct9620/kobako/commit/72839bac6186e81a1d4323bd3f1eb4f10abf3d64))
* **kobako:** make a repeated ctx.bind override last-wins ([0f2c298](https://github.com/elct9620/kobako/commit/0f2c298bc58b8d40284a9ba1d1947b8718ac714c))

## [0.11.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.10.2...kobako-sdk-v0.11.0) (2026-07-19)


### Miscellaneous Chores

* **kobako-sdk:** Synchronize kobako crates versions

## [0.10.2](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.10.1...kobako-sdk-v0.10.2) (2026-07-18)


### Miscellaneous Chores

* **kobako-sdk:** Synchronize kobako crates versions

## [0.10.1](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.10.0...kobako-sdk-v0.10.1) (2026-07-17)


### Miscellaneous Chores

* **kobako-sdk:** Synchronize kobako crates versions

## [0.10.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.9.0...kobako-sdk-v0.10.0) (2026-07-12)


### Features

* **sdk:** add the Extension install mechanism to the Rust host SDK ([4043f76](https://github.com/elct9620/kobako/commit/4043f764b7038619a30c16542ed38d566e4a72a9))

## [0.9.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.8.0...kobako-sdk-v0.9.0) (2026-07-11)


### Features

* **sandbox:** flatten Service registration to path-valued bind ([0876006](https://github.com/elct9620/kobako/commit/0876006455544fd82eb7555ee80c149d98843719))


### Bug Fixes

* **codec:** reject the Fault envelope in Rust host payload positions ([bdf2ed7](https://github.com/elct9620/kobako/commit/bdf2ed78fde2798bdc15f4e969bda228cf482f4b))

## [0.8.0](https://github.com/elct9620/kobako/compare/kobako-sdk-v0.7.0...kobako-sdk-v0.8.0) (2026-07-08)


### Features

* **crates:** add the kobako host SDK skeleton ([8a99d09](https://github.com/elct9620/kobako/commit/8a99d09ef7068a6738d44f1a735d39516b24156b))
* **crates:** add the parity runner to the kobako SDK ([998f059](https://github.com/elct9620/kobako/commit/998f059abd308ef921c295658aaf8377febb44e2))
* **crates:** grow the SDK capability-Handle table ([f93fe8f](https://github.com/elct9620/kobako/commit/f93fe8f3dce2509cfa527229f8f593f4d816b940))
* **crates:** grow the SDK Member block-yield seam ([4404713](https://github.com/elct9620/kobako/commit/44047130f309a2c935198077fb4f7f86839355e7))
* **crates:** grow the SDK preload and run invocation seams ([d8d5fe2](https://github.com/elct9620/kobako/commit/d8d5fe268a56d45dad4f8b35a25e942a559dcd5f))
* **crates:** honor the respond_to_guest narrowing on the SDK Member seam ([0f5eff1](https://github.com/elct9620/kobako/commit/0f5eff16a1e9f2229ad9d9c9316bf94e92035301))
* **crates:** let a resolved Handle recover its concrete member type ([abd5502](https://github.com/elct9620/kobako/commit/abd55029a44a7631d323c3aec3b625d9692f9c5b))
* **crates:** mark the SDK Error taxonomy non_exhaustive ([001fc69](https://github.com/elct9620/kobako/commit/001fc69e637d2c046f55cb517f9d9cf931793715))


### Bug Fixes

* **crates:** give SetupError a Display so Error::Setup reads cleanly ([bc8b128](https://github.com/elct9620/kobako/commit/bc8b128c9e296319c7fef47441b412d2ce345dff))
