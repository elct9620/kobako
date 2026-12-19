//! The ABI's fixed values — the names and limits a host and a guest must
//! already agree on before either can read the other's bytes.
//!
//! The symbols that carry the ABI are declared where they are
//! implemented: the guest contract crate emits the exports, the driver
//! resolves them and provides the imports. What lives here is what both
//! sides must spell the same way.

/// Spell an ABI name as a literal, for the attributes that accept no
/// constant: a guest's `export_name`, and its `wasm_import_module` through
/// `(host => $then)`, which hands the host interface to `$then!`.
///
/// `wasm_import_module` takes no macro, so the host interface is spelled
/// once more there; a build whose spelling no longer matches
/// `HOST_INTERFACE` fails.
#[doc(hidden)]
#[macro_export]
macro_rules! abi_name {
    (version) => {
        "0.6.0"
    };
    (guest) => {
        concat!("kobako:abi/guest@", $crate::abi_name!(version))
    };
    (host) => {
        concat!("kobako:abi/host@", $crate::abi_name!(version))
    };
    (host => $then:ident) => {
        $crate::abi_name!(@import $then "kobako:abi/host@0.6.0");
    };
    (@import $then:ident $module:literal) => {
        $then!($module);
        const _: () = assert!($crate::abi::is_host_interface($module));
    };
    (downcall) => {
        "downcall"
    };
    (downcall_export) => {
        concat!($crate::abi_name!(guest), "#", $crate::abi_name!(downcall))
    };
    (upcall) => {
        "upcall"
    };
    (preamble) => {
        "preamble"
    };
    (world) => {
        "guest-binary"
    };
}

/// The Guest ABI version, as the semver every ABI name carries. A host
/// accepts a Guest Binary only when its names carry this one, so a framing
/// or symbol change is an increment rather than a negotiation. A new request
/// tag needs neither, but a new answer arm is an increment.
pub const ABI_VERSION: &str = abi_name!(version);

/// The interface a Guest Binary exports its downcall under.
pub const GUEST_INTERFACE: &str = abi_name!(guest);

/// The interface a Guest Binary imports the upcall and the Preamble from.
pub const HOST_INTERFACE: &str = abi_name!(host);

/// The guest function a host calls with each request.
pub const DOWNCALL: &str = abi_name!(downcall);

/// The core export the downcall stands under: its interface, `#`, then the
/// function, as the Canonical ABI's legacy core naming spells it.
pub const DOWNCALL_EXPORT: &str = abi_name!(downcall_export);

/// The host function a guest calls with each Call.
pub const UPCALL: &str = abi_name!(upcall);

/// The host function a guest calls for the Preamble of its Invocation.
pub const PREAMBLE: &str = abi_name!(preamble);

/// The world a Guest Binary is, within the `kobako:abi` package.
pub const WORLD: &str = abi_name!(world);

/// The `kobako:abi` package in WIT: the host interface a Guest Binary
/// imports, the guest interface it exports, and `WORLD` naming both. A
/// toolchain that leaves a core module's world out, as a preview1 one does,
/// is handed this one.
pub const WIT: &str = concat!(
    "package kobako:abi@",
    abi_name!(version),
    ";\n\ninterface host {\n  ",
    abi_name!(upcall),
    ": func(request: list<u8>) -> list<u8>;\n  ",
    abi_name!(preamble),
    ": func() -> list<u8>;\n}\n\ninterface guest {\n  ",
    abi_name!(downcall),
    ": func(request: list<u8>) -> list<u8>;\n}\n\nworld ",
    abi_name!(world),
    " {\n  import host;\n  export guest;\n}\n",
);

/// Whether `module` spells `HOST_INTERFACE`, readable in a const context.
#[doc(hidden)]
pub const fn is_host_interface(module: &str) -> bool {
    let (module, host) = (module.as_bytes(), HOST_INTERFACE.as_bytes());
    if module.len() != host.len() {
        return false;
    }
    let mut i = 0;
    while i < host.len() {
        if module[i] != host[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The largest message either side sends: 16 MiB, the whole Envelope
/// rather than the payload alone. A larger one is a wire violation the
/// receiving side refuses before allocating for it.
pub const MAX_MESSAGE_LEN: usize = 16 * 1024 * 1024;
