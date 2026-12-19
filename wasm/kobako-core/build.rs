//! Encodes the world a Guest Binary is — the `kobako:abi` interfaces it
//! imports and exports — as the `component-type` section a WASI 0.2 link
//! needs to lift the module into a component. The names come from
//! `kobako-transport`, so the section and the exports `export_guest!`
//! spells cannot disagree.

use std::path::PathBuf;
use std::{env, fs};

use kobako_transport::abi::{ABI_VERSION, DOWNCALL, PREAMBLE, UPCALL};
use wit_component::StringEncoding;
use wit_parser::Resolve;

/// The world's name within the `kobako:abi` package.
const WORLD: &str = "guest-binary";

fn main() {
    let wit = format!(
        "package kobako:abi@{ABI_VERSION};

        interface host {{
            {UPCALL}: func(request: list<u8>) -> list<u8>;
            {PREAMBLE}: func() -> list<u8>;
        }}

        interface guest {{
            {DOWNCALL}: func(request: list<u8>) -> list<u8>;
        }}

        world {WORLD} {{
            import host;
            export guest;
        }}"
    );
    let mut resolve = Resolve::default();
    let package = resolve
        .push_str("kobako-abi.wit", &wit)
        .expect("the kobako:abi WIT parses");
    let world = resolve
        .select_world(&[package], Some(WORLD))
        .expect("the kobako:abi package declares its world");
    let section =
        wit_component::metadata::encode(&resolve, world, StringEncoding::UTF8, None, false)
            .expect("the kobako:abi world encodes");
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    fs::write(out.join("component_type.bin"), section).expect("OUT_DIR is writable");
}
