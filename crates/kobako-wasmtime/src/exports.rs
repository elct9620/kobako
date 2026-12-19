//! Per-invocation wasmtime export handles for the host-driven ABI
//! surface.
//!
//! Each ABI export is named and typed once, here, against each fresh
//! per-invocation instance. The invocation body and the host imports
//! running inside it both drive the guest through these handles, never
//! by looking an export up by name. Distinct from `crate::cache` (the
//! process-wide Engine and compiled cache): this carries *which guest
//! function to call*, per invocation.

use wasmtime::component::{Func as ComponentFunc, Instance as ComponentInstance, WasmList};
use wasmtime::{AsContextMut, Instance as WtInstance, Memory, TypedFunc};

use kobako_runtime::endpoint::INCOMPATIBLE_RUNTIME_MESSAGE;
use kobako_runtime::error::Trap;
use kobako_transport::abi::{DOWNCALL, DOWNCALL_EXPORT, GUEST_INTERFACE};

/// The resolved host-driven export handles of one instance, as the kind of
/// Wasm the Guest Binary is.
///
/// The handles are indices into the owning Store, not borrows of the
/// `Instance` — they stay valid for the Store's lifetime, which is why
/// no `Instance` field is kept, and why a clone can ride in the Store's
/// own data for the host imports to reach.
#[derive(Clone)]
pub(crate) enum Exports {
    Module(ModuleExports),
    Component(ComponentExports),
}

/// A core module's handles. Each is `Option` because test fixtures (a
/// minimal "ping" module) need not provide them; real `kobako.wasm` always
/// does, and the run path surfaces a `Trap` when a handle is `None`.
#[derive(Clone)]
pub(crate) struct ModuleExports {
    pub(crate) downcall: Option<TypedFunc<(u32, u32), u32>>,
    pub(crate) realloc: Option<TypedFunc<(u32, u32, u32, u32), u32>>,
    pub(crate) memory: Option<Memory>,
}

/// A component's downcall, kept only when it takes and answers the ABI's
/// `list<u8>`, so one of another type is as absent as a missing one.
#[derive(Clone)]
pub(crate) struct ComponentExports {
    pub(crate) downcall: Option<ComponentFunc>,
}

impl ComponentExports {
    pub(crate) fn resolve(instance: &ComponentInstance, mut ctx: impl AsContextMut) -> Self {
        let downcall = instance
            .get_export_index(&mut ctx, None, GUEST_INTERFACE)
            .and_then(|guest| instance.get_export_index(&mut ctx, Some(&guest), DOWNCALL))
            .and_then(|index| instance.get_func(&mut ctx, index))
            .filter(|func| func.typed::<(&[u8],), (WasmList<u8>,)>(&ctx).is_ok());
        Self { downcall }
    }
}

impl ModuleExports {
    /// A missing export is not an error here, because the test fixture is a
    /// bare module; presence is enforced at invocation time.
    pub(crate) fn resolve(instance: &WtInstance, mut ctx: impl AsContextMut) -> Self {
        Self {
            downcall: instance
                .get_typed_func::<(u32, u32), u32>(&mut ctx, DOWNCALL_EXPORT)
                .ok(),
            realloc: instance
                .get_typed_func::<(u32, u32, u32, u32), u32>(&mut ctx, "cabi_realloc")
                .ok(),
            memory: instance.get_memory(&mut ctx, "memory"),
        }
    }
}

pub(crate) fn require<T>(export: Option<&T>) -> Result<&T, Trap> {
    export.ok_or_else(|| Trap::Other(INCOMPATIBLE_RUNTIME_MESSAGE.to_string()))
}

#[cfg(test)]
mod tests {
    //! The ABI is a closed set of guest exports, so the bundled Guest
    //! Binary is read for what it exports rather than only for whether
    //! `resolve` finds what it looks up — an extra entry point would pass
    //! every lookup. A missing binary is a hard failure under
    //! CI (which always builds it) and a silent skip locally.
    use std::ops::Range;
    use std::path::Path;

    use kobako_transport::abi::DOWNCALL_EXPORT;
    use wasmparser::{ExternalKind, Parser, Payload};
    use wasmtime::{Linker, Module, Store};

    use crate::abi;
    use crate::cache::{load_compiled, load_engine, Compiled};
    use crate::guest_binary;
    use crate::trap::NO_TIMEOUT_EPOCH_DELTA;

    const WASM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/kobako.wasm");

    /// The Canonical ABI's allocator, which the Guest Binary's own core
    /// module exports for the host to lower a list into.
    const REALLOC: &str = "cabi_realloc";

    /// The bundled Guest Binary's bytes, or `None` where it is not built.
    fn guest_binary() -> Option<Vec<u8>> {
        let path = Path::new(WASM);
        guest_binary::built(path.exists(), "data/kobako.wasm")
            .then(|| std::fs::read(path).expect("the Guest Binary must read"))
    }

    /// The core module inside the component in `bytes` that exports
    /// `name`: the Guest Binary's own code, apart from the shims the
    /// component's link adds.
    fn core_module_exporting<'a>(bytes: &'a [u8], name: &str) -> &'a [u8] {
        let ranges: Vec<Range<usize>> = Parser::new(0)
            .parse_all(bytes)
            .filter_map(|payload| match payload.expect("the Guest Binary parses") {
                Payload::ModuleSection {
                    unchecked_range, ..
                } => {
                    let offset =
                        |at: u64| usize::try_from(at).expect("a module lies within the bytes");
                    Some(offset(unchecked_range.start)..offset(unchecked_range.end))
                }
                _ => None,
            })
            .collect();
        ranges
            .into_iter()
            .map(|range| &bytes[range])
            .find(|module| exports_function(module, name))
            .unwrap_or_else(|| panic!("a core module in the Guest Binary exports {name}"))
    }

    fn exports_function(module: &[u8], name: &str) -> bool {
        Parser::new(0)
            .parse_all(module)
            .any(|payload| match payload {
                Ok(Payload::ExportSection(section)) => section.into_iter().any(|export| {
                    export.is_ok_and(|export| {
                        export.name == name && export.kind == ExternalKind::Func
                    })
                }),
                _ => false,
            })
    }

    // @behavior RT-068
    #[test]
    fn the_guest_binary_exports_the_abi_functions_and_nothing_else() {
        let path = Path::new(WASM);
        if !guest_binary::built(path.exists(), "data/kobako.wasm") {
            return;
        }
        let Compiled::Component(component) =
            load_compiled(path).expect("the Guest Binary must load")
        else {
            panic!("data/kobako.wasm must be a component");
        };

        assert_eq!(
            abi::component_export_names(&component, load_engine().expect("the engine builds")),
            [DOWNCALL_EXPORT],
            "data/kobako.wasm read through its component type must export exactly the ABI's functions"
        );
    }

    // @behavior RT-375
    #[test]
    fn the_guest_binary_hands_an_empty_list_no_room_and_traps_with_none_left() {
        let Some(bytes) = guest_binary() else {
            return;
        };
        let engine = load_engine().expect("shared engine must be constructible");
        let module = Module::new(engine, core_module_exporting(&bytes, REALLOC))
            .expect("the Guest Binary's core module must compile");
        let mut store = Store::new(engine, ());
        store.set_epoch_deadline(NO_TIMEOUT_EPOCH_DELTA);
        // The allocator reaches no import, as `RT-397` sets, so each may trap.
        let mut linker = Linker::new(engine);
        linker
            .define_unknown_imports_as_traps(&module)
            .expect("each import must take a trap");
        let instance = linker
            .instantiate(&mut store, &module)
            .expect("the Guest Binary's core module must instantiate");
        let realloc = instance
            .get_typed_func::<(i32, i32, i32, i32), i32>(&mut store, REALLOC)
            .expect("the Guest Binary exports cabi_realloc");
        let empty = [
            realloc.call(&mut store, (0, 0, 4, 0)).ok(),
            realloc.call(&mut store, (0, 0, 4, 0)).ok(),
        ];
        let past = realloc.call(&mut store, (0, 0, 1, i32::MAX)).is_err();
        assert_eq!(
            (empty, past),
            ([Some(4), Some(4)], true),
            "cabi_realloc asked twice for an empty list on 4 must answer 4 and take no room, and \
             asked for more room than the Guest Binary has must trap rather than answer 0"
        );
    }

    /// Where a function's calls can lead: the imports it reaches, and whether
    /// it reaches a call through the function table, which could be any.
    #[derive(Debug, Default, PartialEq)]
    struct Reach {
        imports: Vec<String>,
        indirect: bool,
    }

    /// What the export `name` of the module in `bytes` can reach through its
    /// direct calls.
    fn reach_of(bytes: &[u8], name: &str) -> Reach {
        use wasmparser::{Operator, TypeRef};

        let (mut imports, mut start) = (Vec::new(), None);
        let mut bodies: Vec<(Vec<u32>, bool)> = Vec::new();
        for payload in Parser::new(0).parse_all(bytes) {
            match payload.expect("the Guest Binary parses") {
                Payload::ImportSection(section) => {
                    for import in section.into_imports() {
                        let import = import.expect("an import parses");
                        if matches!(import.ty, TypeRef::Func(_)) {
                            imports.push(format!("{}.{}", import.module, import.name));
                        }
                    }
                }
                Payload::ExportSection(section) => {
                    for export in section {
                        let export = export.expect("an export parses");
                        if export.name == name && export.kind == ExternalKind::Func {
                            start = Some(export.index);
                        }
                    }
                }
                Payload::CodeSectionEntry(body) => {
                    let (mut calls, mut indirect) = (Vec::new(), false);
                    let mut reader = body.get_operators_reader().expect("a body parses");
                    while !reader.eof() {
                        match reader.read().expect("an operator parses") {
                            Operator::Call { function_index }
                            | Operator::ReturnCall { function_index } => calls.push(function_index),
                            Operator::CallIndirect { .. }
                            | Operator::ReturnCallIndirect { .. }
                            | Operator::CallRef { .. }
                            | Operator::ReturnCallRef { .. } => indirect = true,
                            _ => {}
                        }
                    }
                    bodies.push((calls, indirect));
                }
                _ => {}
            }
        }

        let mut reach = Reach::default();
        let mut seen = std::collections::HashSet::new();
        let mut pending = vec![start.unwrap_or_else(|| panic!("the module exports {name}"))];
        while let Some(index) = pending.pop() {
            if !seen.insert(index) {
                continue;
            }
            match imports.get(index as usize) {
                Some(import) => reach.imports.push(import.clone()),
                None => {
                    let (calls, indirect) = &bodies[index as usize - imports.len()];
                    reach.indirect |= indirect;
                    pending.extend(calls);
                }
            }
        }
        reach.imports.sort_unstable();
        reach
    }

    // @behavior RT-397
    #[test]
    fn the_guest_binarys_allocator_calls_into_no_host_import() {
        let Some(bytes) = guest_binary() else {
            return;
        };

        assert_eq!(
            reach_of(core_module_exporting(&bytes, REALLOC), REALLOC),
            Reach::default(),
            "cabi_realloc in data/kobako.wasm, followed through its calls, must reach no host \
             import and no call through the function table"
        );
    }
}
