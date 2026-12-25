//! Locking of `Arc<std::sync::Mutex<_>>` handles that async calls hold across `.await`, shared by the
//! Node and wasm bindings.

use crate::core::config::{AdapterPattern, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, ParamDef, TypeRef};
use ahash::AHashSet;

/// A call argument borrowed from a mutex-held handle.
pub(crate) struct HeldHandle<'a> {
    pub name: &'a str,
    pub type_name: &'a str,
    /// Expression of type `Arc<std::sync::Mutex<_>>` where the call is made.
    pub arc: String,
}

/// The `alef_lock_distinct` and `alef_borrow_distinct` functions the emitted borrows call.
pub(crate) fn distinct_lock_helpers() -> String {
    super::template_env::render("generators/lock_distinct.rs.jinja", minijinja::Value::default())
}

/// The `alef_lock_each` and `alef_borrow_each` functions the calls of [`locked_call`] use.
pub(crate) fn each_lock_helpers() -> String {
    super::template_env::render("generators/lock_each.rs.jinja", minijinja::Value::default())
}

/// The ways a generated synchronous method names its own mutex-held receiver, with the handle each
/// one locks. A longer spelling comes before the one it contains.
const RECEIVERS: [(&str, &str); 4] = [
    ("self.inner.lock().unwrap_or_else(|e| e.into_inner())", "&self.inner"),
    ("self.inner.lock().unwrap()", "&self.inner"),
    ("alef_lock_now(&self.inner)?", "&self.inner"),
    ("inner.lock().unwrap()", "&inner"),
];

/// `call`, a synchronous call of the core crate, with every `&T` and `Option<&T>` argument that
/// names a mutex-held handle borrowed through its lock.
///
/// A type named once locks in place. Handles of one type, the method receiver among them, can be
/// the same object, so they are locked together, once each. `receiver` is the type of the method
/// receiver and whether it is borrowed mutably.
pub(crate) fn locked_call(
    mut call: String,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
) -> String {
    struct Borrowed<'a> {
        type_name: &'a str,
        name: &'a str,
        emitted: String,
        optional: bool,
    }
    let borrowed: Vec<Borrowed<'_>> = params
        .iter()
        .filter(|p| p.is_ref && !p.is_mut)
        .filter(|p| !p.original_type.as_deref().is_some_and(|ty| ty.contains("Arc<")))
        .filter_map(|p| {
            let (ty, optional) = match &p.ty {
                TypeRef::Optional(inner) => (inner.as_ref(), true),
                ty => (ty, p.optional),
            };
            let TypeRef::Named(type_name) = ty else { return None };
            if !mutex_types.contains(type_name) {
                return None;
            }
            let name = p.name.as_str();
            let spellings = if optional {
                vec![
                    format!("{name}.as_ref().map(|v| v.inner.as_ref())"),
                    format!("{name}.as_ref().map(|v| &*v.inner)"),
                    format!("{name}.as_ref().map(|v| &v.inner)"),
                ]
            } else {
                vec![format!("{name}.inner.as_ref()"), format!("&{name}.inner")]
            };
            let emitted = spellings
                .into_iter()
                .find(|spelling| call.contains(spelling.as_str()))?;
            Some(Borrowed {
                type_name,
                name,
                emitted,
                optional,
            })
        })
        .collect();

    let taken: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    let mut statements = String::new();
    let mut grouped: Vec<&str> = Vec::new();
    for first in &borrowed {
        if grouped.contains(&first.type_name) {
            continue;
        }
        grouped.push(first.type_name);
        let group: Vec<&Borrowed<'_>> = borrowed.iter().filter(|b| b.type_name == first.type_name).collect();
        let own = receiver
            .filter(|(type_name, _)| *type_name == first.type_name)
            .and_then(|(_, is_mut)| {
                let (spelling, handle) = RECEIVERS.iter().find(|(spelling, _)| call.contains(spelling))?;
                Some((*spelling, *handle, is_mut))
            });
        // A mutably borrowed receiver cannot also be read through an argument.
        if let Some((_, handle, true)) = own {
            for argument in &group {
                let name = argument.name;
                let other = if argument.optional {
                    format!("{name}.as_ref().is_some_and(|v| std::sync::Arc::ptr_eq({handle}, &v.inner))")
                } else {
                    format!("std::sync::Arc::ptr_eq({handle}, &{name}.inner)")
                };
                statements.push_str(&format!(
                    "assert!(!{other}, \"`{name}` is the object the method is called on\"); "
                ));
            }
        }
        let shared_receiver = own.filter(|(_, _, is_mut)| !is_mut);
        if group.len() == 1 && shared_receiver.is_none() {
            let name = first.name;
            let lock = "lock().unwrap_or_else(std::sync::PoisonError::into_inner)";
            let replacement = if first.optional {
                format!("{name}.as_ref().map(|v| v.inner.{lock}).as_deref()")
            } else {
                format!("&{name}.inner.{lock}")
            };
            call = call.replace(&first.emitted, &replacement);
            continue;
        }
        let handles_local = fresh_name(&format!("{}_handles", first.name), &taken);
        let guards_local = fresh_name(&format!("{}_guards", first.name), &taken);
        let borrow = |index: usize| format!("alef_borrow_each({handles_local}, &{guards_local}, {index})");
        let required = |index: usize| format!("{}.expect(\"a required handle\")", borrow(index));
        let mut handles = Vec::new();
        if let Some((spelling, handle, _)) = shared_receiver {
            handles.push(format!("Some({handle})"));
            call = call.replacen(spelling, &required(0), 1);
        }
        for argument in &group {
            let name = argument.name;
            let index = handles.len();
            let (handle, replacement) = if argument.optional {
                (format!("{name}.as_ref().map(|v| &v.inner)"), borrow(index))
            } else {
                (format!("Some(&{name}.inner)"), required(index))
            };
            handles.push(handle);
            call = call.replace(&argument.emitted, &replacement);
        }
        statements.push_str(&format!(
            "let {handles_local} = [{}]; let {guards_local} = alef_lock_each({handles_local}); ",
            handles.join(", ")
        ));
    }
    if statements.is_empty() {
        call
    } else {
        // A bare block would not parse before a method call at the start of a statement.
        format!("std::convert::identity({{ {statements}{call} }})")
    }
}

/// `base`, extended with `_` until no name of `taken` (the enclosing parameters) equals it, so a
/// generated local never shadows an argument the call still passes.
pub(crate) fn fresh_name(base: &str, taken: &[&str]) -> String {
    let mut name = base.to_owned();
    while taken.contains(&name.as_str()) {
        name.push('_');
    }
    name
}

/// The statements that take the locks and, per handle in order, the expression that borrows it.
///
/// Only handles of one type can be the same object, so a type named once locks inline. `taken`
/// holds the parameter names the locals must not shadow.
pub(crate) fn borrow_handles(handles: &[HeldHandle<'_>], taken: &[&str]) -> (String, Vec<String>) {
    let mut statements = String::new();
    let borrows = handles
        .iter()
        .map(|handle| {
            let same_type: Vec<&HeldHandle<'_>> = handles
                .iter()
                .filter(|other| other.type_name == handle.type_name)
                .collect();
            if same_type.len() == 1 {
                return format!(
                    "&{}.lock().unwrap_or_else(std::sync::PoisonError::into_inner)",
                    handle.arc
                );
            }
            let first = same_type[0].name;
            let index = same_type
                .iter()
                .position(|other| other.name == handle.name)
                .unwrap_or_default();
            let handles_local = fresh_name(&format!("{first}_handles"), taken);
            let guards_local = fresh_name(&format!("{first}_guards"), taken);
            if index == 0 {
                let arcs: Vec<String> = same_type.iter().map(|other| format!("&{}", other.arc)).collect();
                statements.push_str(&format!(
                    "let {handles_local} = [{}]; let {guards_local} = alef_lock_distinct({handles_local}); ",
                    arcs.join(", ")
                ));
            }
            format!("alef_borrow_distinct({handles_local}, &{guards_local}, {index})")
        })
        .collect();
    (statements, borrows)
}

/// The mutex-held types some generated `async` export keeps locked while it is pending, so that a
/// synchronous export must not wait for them.
pub(crate) fn handles_held_across_await(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    mutex_types: &AHashSet<String>,
) -> AHashSet<String> {
    let by_method = api
        .types
        .iter()
        .filter(|typ| typ.methods.iter().any(|method| method.is_async))
        .map(|typ| typ.name.as_str());
    let by_argument = api
        .functions
        .iter()
        .filter(|function| function.is_async)
        .flat_map(|function| &function.params)
        .filter_map(|param| match &param.ty {
            TypeRef::Named(name) => Some(name.as_str()),
            _ => None,
        });
    let by_stream = config
        .adapters
        .iter()
        .filter(|adapter| matches!(adapter.pattern, AdapterPattern::Streaming))
        .filter_map(|adapter| adapter.owner_type.as_deref());
    by_method
        .chain(by_argument)
        .chain(by_stream)
        .filter(|name| mutex_types.contains(*name))
        .map(str::to_owned)
        .collect()
}
