//! Thin CLI over `kobako_baker::bake` — kobako's Guest Binary build invokes it as
//! `kobako-baker <input.wasm> <output.wasm>`.

use anyhow::{Context, Result, bail};

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (Some(input), Some(output), None) = (args.next(), args.next(), args.next()) else {
        bail!("usage: kobako-baker <input.wasm> <output.wasm>");
    };
    let wasm =
        std::fs::read(&input).with_context(|| format!("read {}", input.to_string_lossy()))?;
    let component = kobako_baker::bake(&wasm)?;
    std::fs::write(&output, &component)
        .with_context(|| format!("write {}", output.to_string_lossy()))?;
    Ok(())
}
