//! The guest export the host enters an instance by.
//!
//! It is named and typed once, here, against each fresh per-invocation
//! instance. The invocation body and the host imports running inside it
//! both drive the guest through this handle, never by looking an export up
//! by name. Distinct from `crate::cache` (the process-wide Engine and
//! compiled cache): this carries *which guest function to call*, per
//! invocation.

use wasmtime::AsContextMut;
use wasmtime::component::{Func, Instance, WasmList};

use kobako_transport::abi::{DOWNCALL, GUEST_INTERFACE};

/// The interface a command exports its entry under. WIT's semver finds the
/// one a command built against another WASI 0.2 names.
pub(crate) const RUN_INTERFACE: &str = "wasi:cli/run@0.2.12";

/// The function a command starts at.
const RUN: &str = "run";

/// How the host enters one instance, kept only when it has the type the
/// host calls it with, so one of another type is as absent as a missing
/// one.
///
/// The handle is an index into the owning Store, not a borrow of the
/// `Instance` — it stays valid for the Store's lifetime, which is why
/// no `Instance` field is kept, and why a clone can ride in the Store's
/// own data for the host imports to reach.
#[derive(Clone)]
pub(crate) enum EntryPoint {
    /// The ABI's downcall, which serves every operation. A guest exporting a
    /// command's entry beside it is still entered here.
    Downcall(Func),
    /// A command's `wasi:cli/run`, which runs it as a process and nothing
    /// else.
    Run(Func),
}

impl EntryPoint {
    pub(crate) fn resolve(instance: &Instance, mut ctx: impl AsContextMut) -> Option<Self> {
        let downcall = function_of(instance, &mut ctx, GUEST_INTERFACE, DOWNCALL)
            .filter(|func| func.typed::<(&[u8],), (WasmList<u8>,)>(&ctx).is_ok());
        if let Some(downcall) = downcall {
            return Some(Self::Downcall(downcall));
        }
        function_of(instance, &mut ctx, RUN_INTERFACE, RUN)
            .filter(|func| func.typed::<(), (Result<(), ()>,)>(&ctx).is_ok())
            .map(Self::Run)
    }
}

/// The function `name` that `instance` exports under `interface`.
fn function_of(
    instance: &Instance,
    mut ctx: impl AsContextMut,
    interface: &str,
    name: &str,
) -> Option<Func> {
    let interface = instance.get_export_index(&mut ctx, None, interface)?;
    let function = instance.get_export_index(&mut ctx, Some(&interface), name)?;
    instance.get_func(&mut ctx, function)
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

    use kobako_transport::abi::{DOWNCALL, GUEST_INTERFACE};
    use wasmparser::{ExternalKind, Parser, Payload};
    use wasmtime::component::types::ComponentItem;
    use wasmtime::{Linker, Module, Store};

    use crate::cache::{load_compiled, load_engine};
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
        let component = load_compiled(path).expect("the Guest Binary must load");
        let engine = load_engine().expect("the engine builds");
        let exports: Vec<(String, Vec<String>)> = component
            .component_type()
            .exports(engine)
            .map(|(name, export)| {
                let functions = match export.ty {
                    ComponentItem::ComponentInstance(instance) => instance
                        .exports(engine)
                        .map(|(function, _)| function.to_string())
                        .collect(),
                    _ => Vec::new(),
                };
                (name.to_string(), functions)
            })
            .collect();

        assert_eq!(
            exports,
            [(GUEST_INTERFACE.to_string(), vec![DOWNCALL.to_string()])],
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
        let mut index_set = std::collections::HashSet::new();
        let mut pending = vec![start.unwrap_or_else(|| panic!("the module exports {name}"))];
        while let Some(index) = pending.pop() {
            if !index_set.insert(index) {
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
