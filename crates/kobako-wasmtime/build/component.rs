//! The component half of the generator: each WIT function a Guest Binary
//! built as a component imports becomes one component `Linker` function under
//! its interface, calling the same `Host` trait the core half does. wasmtime
//! lifts the arguments and lowers the answer, as the Canonical ABI's host side
//! has it, so this half only spells each value's component type and turns a
//! resource the guest names into the handle the table numbers it by: the rep
//! wasmtime hands the host is that number.

use std::fmt::Write as _;

use wit_bindgen_core::wit_parser::{
    Function, Handle, InterfaceId, Resolve, Type, TypeDefKind, TypeId,
};

use super::{
    definition_of, functions_of, resources_of, to_camel, to_method_name, to_rust_type, to_snake,
    type_path_of, Import, Trappable,
};

/// Whether a value of `ty` carries a handle anywhere inside it.
pub(super) fn has_handle(resolve: &Resolve, ty: &Type) -> bool {
    let Type::Id(id) = ty else {
        return false;
    };
    match &resolve.types[*id].kind {
        TypeDefKind::Handle(_) | TypeDefKind::Resource => true,
        TypeDefKind::Type(t) | TypeDefKind::List(t) | TypeDefKind::Option(t) => {
            has_handle(resolve, t)
        }
        TypeDefKind::Result(r) => {
            r.ok.as_ref().is_some_and(|t| has_handle(resolve, t))
                || r.err.as_ref().is_some_and(|t| has_handle(resolve, t))
        }
        TypeDefKind::Tuple(t) => t.types.iter().any(|t| has_handle(resolve, t)),
        TypeDefKind::Record(r) => r.fields.iter().any(|f| has_handle(resolve, &f.ty)),
        TypeDefKind::Variant(v) => v
            .cases
            .iter()
            .any(|c| c.ty.as_ref().is_some_and(|t| has_handle(resolve, t))),
        _ => false,
    }
}

/// Where the component spelling of a named type carrying a handle lives: the
/// same name, in its interface's `lowered` module.
fn lowered_path_of(resolve: &Resolve, id: TypeId) -> String {
    let path = type_path_of(resolve, id);
    let (module, name) = path
        .rsplit_once("::")
        .expect("a type path names its module");
    format!("{module}::lowered::{name}")
}

/// How a value of `ty` is spelled as wasmtime lifts and lowers it: a handle
/// as the `Resource` of the handle type, and a named type carrying one as its
/// `lowered` twin.
fn to_component_type(resolve: &Resolve, ty: &Type) -> String {
    let Type::Id(id) = ty else {
        return to_rust_type(resolve, ty);
    };
    let def = definition_of(resolve, *id);
    let resource = |r: TypeId| {
        format!(
            "wasmtime::component::Resource<{}>",
            type_path_of(resolve, definition_of(resolve, r))
        )
    };
    match &resolve.types[def].kind {
        TypeDefKind::Resource => resource(def),
        TypeDefKind::Handle(Handle::Own(r) | Handle::Borrow(r)) => resource(*r),
        TypeDefKind::List(t) => format!("Vec<{}>", to_component_type(resolve, t)),
        TypeDefKind::Option(t) => format!("Option<{}>", to_component_type(resolve, t)),
        TypeDefKind::Result(r) => format!(
            "Result<{}, {}>",
            r.ok.as_ref()
                .map_or("()".into(), |t| to_component_type(resolve, t)),
            r.err
                .as_ref()
                .map_or("()".into(), |t| to_component_type(resolve, t)),
        ),
        TypeDefKind::Tuple(t) => format!(
            "({})",
            t.types
                .iter()
                .map(|t| format!("{},", to_component_type(resolve, t)))
                .collect::<String>()
        ),
        _ if has_handle(resolve, &Type::Id(def)) => lowered_path_of(resolve, def),
        _ => to_rust_type(resolve, ty),
    }
}

/// The expression turning `expr`, a parameter of `ty` as wasmtime lifts it,
/// into what the `Host` method takes, as `to_param_type` spells it: a handle
/// the guest owns taken out of the table, one it lends checked as its kind.
fn lift(resolve: &Resolve, ty: &Type, expr: &str, top: bool) -> String {
    let Type::Id(id) = ty else {
        return expr.into();
    };
    if !has_handle(resolve, ty) {
        return expr.into();
    }
    let def = definition_of(resolve, *id);
    match &resolve.types[def].kind {
        TypeDefKind::Handle(handle) => {
            let (method, r) = match handle {
                Handle::Own(r) if top => ("take_handle", r),
                Handle::Own(_) => unreachable!("no import takes an owned handle inside a value"),
                Handle::Borrow(r) => ("lift_handle", r),
            };
            let path = type_path_of(resolve, definition_of(resolve, *r));
            format!("host.{method}({path}({expr}.rep()))?")
        }
        TypeDefKind::Option(t) => format!(
            "match {expr} {{ Some(e) => Some({}), None => None }}",
            lift(resolve, t, "e", top)
        ),
        TypeDefKind::List(t) => format!(
            "{expr}.into_iter().map(|e| Ok({})).collect::<wasmtime::Result<Vec<_>>>()?",
            lift(resolve, t, "e", false)
        ),
        other => unreachable!("no import takes a handle inside {other:?}"),
    }
}

/// The expression turning `expr`, a value of `ty` as the `Host` answers it,
/// into what wasmtime lowers: a handle the guest now owns as the `Resource`
/// whose rep is its number.
fn lower(resolve: &Resolve, ty: &Type, expr: &str, depth: usize) -> String {
    let Type::Id(id) = ty else {
        return expr.into();
    };
    if !has_handle(resolve, ty) {
        return expr.into();
    }
    let def = definition_of(resolve, *id);
    let e = format!("e{depth}");
    let next = depth + 1;
    match &resolve.types[def].kind {
        TypeDefKind::Resource | TypeDefKind::Handle(_) => {
            format!("wasmtime::component::Resource::new_own({expr}.0)")
        }
        TypeDefKind::Option(t) => {
            format!("{expr}.map(|{e}| {})", lower(resolve, t, &e, next))
        }
        TypeDefKind::List(t) => format!(
            "{expr}.into_iter().map(|{e}| {}).collect::<Vec<_>>()",
            lower(resolve, t, &e, next)
        ),
        TypeDefKind::Result(r) => {
            let ok =
                r.ok.as_ref()
                    .map_or(e.clone(), |t| lower(resolve, t, &e, next));
            let err = r
                .err
                .as_ref()
                .map_or(e.clone(), |t| lower(resolve, t, &e, next));
            format!("{expr}.map(|{e}| {ok}).map_err(|{e}| {err})")
        }
        TypeDefKind::Tuple(t) => {
            let names = (0..t.types.len())
                .map(|i| format!("{e}_{i}"))
                .collect::<Vec<_>>();
            let parts = t
                .types
                .iter()
                .zip(&names)
                .map(|(t, n)| format!("{},", lower(resolve, t, n, next)))
                .collect::<String>();
            format!("{{ let ({},) = {expr}; ({parts}) }}", names.join(", "))
        }
        _ => format!("{}::from({expr})", lowered_path_of(resolve, def)),
    }
}

/// The derive a named type takes so wasmtime lifts and lowers it, and the
/// WIT name each of its fields or cases goes by.
pub(super) fn derives(kind: &str) -> String {
    format!(
        "#[derive(wasmtime::component::ComponentType, wasmtime::component::Lift, \
         wasmtime::component::Lower)]\n#[component({kind})]\n"
    )
}

pub(super) fn named(wit: &str) -> String {
    format!("#[component(name = {wit:?})]\n")
}

/// The `lowered` module of one interface: each named type carrying a handle
/// spelled as wasmtime lowers it, made from the `Host`'s answer.
pub(super) fn write_lowered(resolve: &Resolve, id: InterfaceId, out: &mut String) {
    let interface = &resolve.interfaces[id];
    let carrying = interface
        .types
        .iter()
        .filter(|(_, ty)| {
            matches!(
                resolve.types[**ty].kind,
                TypeDefKind::Record(_) | TypeDefKind::Variant(_)
            ) && has_handle(resolve, &Type::Id(**ty))
        })
        .collect::<Vec<_>>();
    if carrying.is_empty() {
        return;
    }
    out.push_str("pub mod lowered {\n");
    for (wit, ty) in carrying {
        let name = to_camel(wit);
        let host = type_path_of(resolve, *ty);
        match &resolve.types[*ty].kind {
            TypeDefKind::Record(record) => {
                out.push_str(&derives("record"));
                let _ = writeln!(out, "pub struct {name} {{");
                for field in &record.fields {
                    let _ = writeln!(
                        out,
                        "{}pub {}: {},",
                        named(&field.name),
                        to_snake(&field.name),
                        to_component_type(resolve, &field.ty)
                    );
                }
                let _ = writeln!(
                    out,
                    "}}\nimpl From<{host}> for {name} {{\nfn from(e: {host}) -> Self {{ Self {{"
                );
                for field in &record.fields {
                    let field_name = to_snake(&field.name);
                    let _ = writeln!(
                        out,
                        "{field_name}: {},",
                        lower(resolve, &field.ty, &format!("e.{field_name}"), 0)
                    );
                }
                out.push_str("} }\n}\n");
            }
            TypeDefKind::Variant(variant) => {
                out.push_str(&derives("variant"));
                let _ = writeln!(out, "pub enum {name} {{");
                for case in &variant.cases {
                    out.push_str(&named(&case.name));
                    match &case.ty {
                        Some(ty) => {
                            let _ = writeln!(
                                out,
                                "{}({}),",
                                to_camel(&case.name),
                                to_component_type(resolve, ty)
                            );
                        }
                        None => {
                            let _ = writeln!(out, "{},", to_camel(&case.name));
                        }
                    }
                }
                let _ = writeln!(
                    out,
                    "}}\nimpl From<{host}> for {name} {{\nfn from(e: {host}) -> Self {{ match e {{"
                );
                for case in &variant.cases {
                    let case_name = to_camel(&case.name);
                    match &case.ty {
                        Some(ty) => {
                            let _ = writeln!(
                                out,
                                "{host}::{case_name}(p) => Self::{case_name}({}),",
                                lower(resolve, ty, "p", 0)
                            );
                        }
                        None => {
                            let _ = writeln!(out, "{host}::{case_name} => Self::{case_name},");
                        }
                    }
                }
                out.push_str("} }\n}\n");
            }
            _ => unreachable!("only records and variants are filtered in"),
        }
    }
    out.push_str("}\n");
}

/// `add_to_component_linker`, linking every import under its interface's
/// instance, and each resource the guest may drop with the `Host`'s drop as
/// its destructor; and `LINKED`, naming what it links for a test to compare.
pub(super) fn write_component_linker(resolve: &Resolve, imports: &[Import], out: &mut String) {
    out.push_str(
        "#[allow(unused_mut, unused_variables, clippy::all)]\n\
         pub fn add_to_component_linker<T: Host + 'static>(\
         linker: &mut wasmtime::component::Linker<T>) -> wasmtime::Result<()> {\n",
    );
    for (id, names) in imports {
        let instance = resolve.id_of(*id).expect("a named interface");
        let _ = writeln!(out, "{{\nlet mut inst = linker.instance({instance:?})?;");
        let interface = to_snake(resolve.interfaces[*id].name.as_deref().expect("named"));
        for (name, ty) in resources_of(resolve, *id, names) {
            let path = type_path_of(resolve, ty);
            let _ = writeln!(
                out,
                "inst.resource({name:?}, wasmtime::component::ResourceType::host::<{path}>(), \
                 |mut store: wasmtime::StoreContextMut<'_, T>, rep: u32| -> wasmtime::Result<()> {{ \
                 let host = store.data_mut(); host.{interface}_{}_drop({path}(rep))?; \
                 host.syscall_exit_to_user_mode().map_or(Ok(()), Err) }})?;",
                to_snake(name)
            );
        }
        for func in functions_of(resolve, *id, names) {
            write_function(resolve, *id, func, out);
        }
        out.push_str("}\n");
    }
    out.push_str("Ok(())\n}\n");
    out.push_str("/// Each interface's functions the linker links, resource drops included.\n");
    out.push_str("#[cfg(test)]\npub const LINKED: &[(&str, &[&str])] = &[\n");
    for (id, names) in imports {
        let instance = resolve.id_of(*id).expect("a named interface");
        let _ = writeln!(out, "({instance:?}, &{names:?}),");
    }
    out.push_str("];\n");
}

fn write_function(resolve: &Resolve, id: InterfaceId, func: &Function, out: &mut String) {
    let names = func
        .params
        .iter()
        .map(|p| format!("{},", to_snake(&p.name)))
        .collect::<String>();
    let types = func
        .params
        .iter()
        .map(|p| format!("{},", to_component_type(resolve, &p.ty)))
        .collect::<String>();
    let args = func
        .params
        .iter()
        .map(|p| lift(resolve, &p.ty, &to_snake(&p.name), true))
        .collect::<Vec<_>>();
    let method = to_method_name(resolve, id, func);
    let mut body = String::from("let host = store.data_mut();\n");
    for (i, arg) in args.iter().enumerate() {
        let _ = writeln!(body, "let a{i} = {arg};");
    }
    let call_args = (0..args.len())
        .map(|i| format!("a{i}"))
        .collect::<Vec<_>>()
        .join(", ");
    let call = match Trappable::of(resolve, func) {
        Some(trappable) => format!(
            "match host.{method}({call_args}) {{ Ok(answer) => Ok(answer), \
             Err(err) => Err({}) }}",
            trappable.convert_call_of(resolve, "host")
        ),
        None => format!("host.{method}({call_args})?"),
    };
    let _ = writeln!(body, "let answer = {call};");
    body.push_str("if let Some(trap) = host.syscall_exit_to_user_mode() { return Err(trap); }\n");
    let (result, value) = match &func.result {
        Some(ty) => (
            format!("({},)", to_component_type(resolve, ty)),
            format!("({},)", lower(resolve, ty, "answer", 0)),
        ),
        None => ("()".to_string(), "()".to_string()),
    };
    let _ = writeln!(
        out,
        "inst.func_wrap({:?}, |mut store: wasmtime::StoreContextMut<'_, T>, ({names}): ({types})| \
         -> wasmtime::Result<{result}> {{\n{body}Ok({value})\n}})?;",
        func.name
    );
}
