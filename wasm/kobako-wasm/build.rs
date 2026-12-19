//! Hands a WASI 0.2 link the world of the bake entry, so the component it
//! makes exports that entry beside the `kobako:abi` world.

use std::env;

fn main() {
    println!("cargo:rerun-if-changed=wit/bake.wit");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("p2") {
        let manifest = env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR");
        println!("cargo:rustc-link-arg-cdylib=--component-type={manifest}/wit/bake.wit");
    }
}
