//! Locking of `Arc<std::sync::Mutex<_>>` handles that async calls hold across `.await`, shared by the
//! Node and wasm bindings.

use crate::core::config::{AdapterPattern, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, ParamDef, TypeDef, TypeRef};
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

/// The `AlefLock` trait and the `alef_lock_each` functions the calls of [`locked_call`] use.
pub(crate) fn each_lock_helpers() -> String {
    super::template_env::render("generators/lock_each.rs.jinja", minijinja::Value::default())
}

/// The ways a generated synchronous method names its own mutex-held receiver, with the handle each
/// one locks. A longer spelling comes before the one it contains.
const RECEIVERS: [(&str, &str); 6] = [
    ("self.inner.lock().unwrap_or_else(|e| e.into_inner())", "&self.inner"),
    (
        "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)",
        "&self.inner",
    ),
    ("alef_lock_now(&self.inner)?", "&self.inner"),
    ("alef_wasm_lock(&self.inner)?", "&self.inner"),
    ("alef_magnus_lock_now(&inner)?", "&inner"),
    (
        "inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)",
        "&inner",
    ),
];

/// How a synchronous export of one host locks a handle an async call may be holding: it throws
/// instead of waiting.
#[derive(Clone, Copy)]
pub(crate) enum Busy {
    Node,
    Wasm,
    /// The lock fails with `?` on an `Option`; see [`raise_busy_ruby`].
    Ruby,
}

/// The mutex-held types an async export keeps locked while pending, and how to refuse them.
pub(crate) type BusyHandles<'a> = Option<(Busy, &'a AHashSet<String>)>;

impl Busy {
    fn lock_each(self, handles: &str) -> String {
        match self {
            Self::Node => format!("alef_lock_each_with({handles}, alef_lock_now)?"),
            Self::Wasm => format!("alef_lock_each_with({handles}, alef_wasm_lock)?"),
            Self::Ruby => {
                format!("alef_lock_each_with({handles}, |handle| alef_magnus_lock_now(handle).ok_or(())){RUBY_REFUSED}")
            }
        }
    }
}

const RUBY_REFUSED: &str = ".ok()?";

/// The [`each_lock_helpers`] support for handles behind a `tokio::sync::Mutex`.
pub(crate) fn tokio_lock_helper() -> String {
    super::template_env::render("generators/lock_each_tokio.rs.jinja", minijinja::Value::default())
}

/// The `alef_hold_across_await` function, for an async export that must be `Send`.
pub(crate) fn hold_across_await_helper() -> String {
    super::template_env::render("generators/hold_across_await.rs.jinja", minijinja::Value::default())
}

/// `call`, a locked Ruby call, raising where it is written rather than inside a closure returning
/// an `Option`.
pub(crate) fn raise_busy_ruby(call: &str) -> String {
    call.replace(RUBY_REFUSED, ".ok().ok_or_else(alef_magnus_busy)?")
        .replace(
            "alef_magnus_lock_now(&inner)?",
            "alef_magnus_lock_now(&inner).ok_or_else(alef_magnus_busy)?",
        )
}

/// Where `spelling` starts in `call` without continuing a longer identifier or field path, so that
/// `other.inner` is not found inside `another.inner`.
fn find_expression(call: &str, spelling: &str) -> Option<usize> {
    let continues = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let starts_with_name = spelling.starts_with(|c: char| c.is_alphanumeric() || c == '_');
    call.match_indices(spelling)
        .map(|(at, _)| at)
        .find(|&at| !starts_with_name || !call[..at].ends_with(continues))
}

fn replace_expression(call: &str, spelling: &str, replacement: &str) -> String {
    let mut done = String::new();
    let mut rest = call;
    while let Some(at) = find_expression(rest, spelling) {
        done.push_str(&rest[..at]);
        done.push_str(replacement);
        rest = &rest[at + spelling.len()..];
    }
    done.push_str(rest);
    done
}

struct Borrowed<'a> {
    type_name: &'a str,
    name: &'a str,
    emitted: String,
    optional: bool,
    mutable: bool,
}

/// The parameters of `params` that `call` borrows out of a mutex-held handle.
fn borrowed_handles<'a>(call: &str, params: &'a [ParamDef], mutex_types: &AHashSet<String>) -> Vec<Borrowed<'a>> {
    params
        .iter()
        .filter(|p| p.is_ref)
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
            // A required parameter behind an optional one is unwrapped where it is passed.
            let promoted = format!("{name}.expect(\"'{name}' is required\").inner");
            let mut spellings = vec![(format!("{promoted}.as_ref()"), false), (format!("&{promoted}"), false)];
            if optional {
                spellings.extend(
                    [
                        format!("{name}.as_ref().map(|v| v.inner.as_ref())"),
                        format!("{name}.as_ref().map(|v| &*v.inner)"),
                        format!("{name}.as_ref().map(|v| &v.inner)"),
                        format!("{name}.as_ref().map(|v| &mut *v.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner))"),
                    ]
                    .map(|spelling| (spelling, true)),
                );
            } else {
                spellings.extend([format!("{name}.inner.as_ref()"), format!("&{name}.inner")].map(|s| (s, false)));
            }
            let (emitted, optional) = spellings
                .into_iter()
                .find(|(spelling, _)| find_expression(call, spelling).is_some())?;
            Some(Borrowed {
                type_name,
                name,
                emitted,
                optional,
                mutable: p.is_mut,
            })
        })
        .collect()
}

/// `call`, a synchronous call of the core crate, with every `&T` and `Option<&T>` argument that
/// names a mutex-held handle borrowed through its lock.
pub(crate) fn locked_call(
    call: String,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
) -> String {
    locked_call_refusing(call, params, mutex_types, receiver, None)
}

/// How an export takes the handles it borrows.
#[derive(Clone, Copy)]
enum Locking<'a> {
    Sync(BusyHandles<'a>),
    /// Inside a future: a `tokio::sync::Mutex` is awaited.
    Async,
    /// Inside a Ruby future: each lock is recorded, so synchronous methods raise instead of waiting.
    MagnusHold,
}

impl Locking<'_> {
    /// The lock of one required handle where it is passed, when no group is needed.
    fn inline(self, argument: &Borrowed<'_>) -> Option<String> {
        let name = argument.name;
        let (borrow, reborrow) = if argument.mutable {
            ("&mut ", "&mut *")
        } else {
            ("&", "&*")
        };
        match self {
            Self::Sync(Some((_, held))) if held.contains(argument.type_name) => None,
            Self::Sync(_) if argument.optional => {
                let view = if argument.mutable { "as_deref_mut" } else { "as_deref" };
                Some(format!("{name}.as_ref().map(|v| v.inner.alef_lock()).{view}()"))
            }
            // Neither a future nor a recorded lock can be taken inside an `Option::map` closure.
            _ if argument.optional => None,
            Self::Sync(_) => Some(format!("{borrow}{name}.inner.alef_lock()")),
            Self::Async => Some(format!("{reborrow}{name}.inner.alef_lock_async().await")),
            Self::MagnusHold => Some(format!("{borrow}alef_magnus_hold(&{name}.inner)")),
        }
    }

    fn lock_each(self, type_name: &str, handles: &str) -> String {
        match self {
            Self::Sync(Some((busy, held))) if held.contains(type_name) => busy.lock_each(handles),
            Self::Sync(_) => format!("alef_lock_each({handles})"),
            Self::Async => format!("alef_lock_each_async({handles}).await"),
            Self::MagnusHold => format!(
                "alef_lock_each_with({handles}, |handle| Ok::<_, std::convert::Infallible>(alef_magnus_hold(handle)))\
                 .unwrap_or_else(|never| match never {{}})"
            ),
        }
    }
}

/// `core_call`, a call of an async core function, awaited with every `&T` and `Option<&T>` argument
/// that names a mutex-held handle borrowed through its lock, the method receiver with them. The
/// result is used inside the future, in place of `core_call.await`. `None` when no argument needs it.
pub(crate) fn locked_await(
    core_call: &str,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
) -> Option<String> {
    locked_await_with(core_call, params, mutex_types, receiver, Locking::Async)
}

/// The statements with which an async Ruby export refuses, before it locks, each handle held by the
/// call running the host callback it was made from: the receiver, and every borrowed argument.
pub(crate) fn magnus_refuse_reentry(
    receiver: bool,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
) -> Vec<String> {
    let refuse = |handle: String| format!("alef_magnus_refuse_reentry(&{handle}.inner)?;");
    let arguments = params.iter().filter(|p| p.is_ref).filter_map(|p| {
        let (ty, optional) = match &p.ty {
            TypeRef::Optional(inner) => (inner.as_ref(), true),
            ty => (ty, p.optional),
        };
        let TypeRef::Named(type_name) = ty else { return None };
        if !mutex_types.contains(type_name) {
            return None;
        }
        Some(if optional {
            format!("if let Some(v) = &{} {{ {} }}", p.name, refuse("v".to_string()))
        } else {
            refuse(p.name.clone())
        })
    });
    receiver
        .then(|| refuse("self".to_string()))
        .into_iter()
        .chain(arguments)
        .collect()
}

/// [`locked_await`] for Ruby.
pub(crate) fn held_await(
    core_call: &str,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
) -> Option<String> {
    locked_await_with(core_call, params, mutex_types, receiver, Locking::MagnusHold)
}

fn locked_await_with(
    core_call: &str,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
    locking: Locking<'_>,
) -> Option<String> {
    if borrowed_handles(core_call, params, mutex_types).is_empty() {
        return None;
    }
    Some(lock_call(
        format!("{core_call}.await"),
        params,
        mutex_types,
        receiver,
        locking,
    ))
}

/// Fail generation for a `&mut` handle parameter no binding can pass: one whose type bindings share
/// immutably, or, unless `may_alias`, one that another handle of the same call could name too.
/// Sanitized items and other stubs are left alone.
pub(crate) fn reject_unsupported_mut_handles<'a>(
    functions: impl Iterator<Item = &'a FunctionDef>,
    types: impl Iterator<Item = &'a TypeDef>,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    may_alias: bool,
) -> anyhow::Result<()> {
    let free = functions
        .filter(|f| !f.sanitized)
        .map(|f| (f.name.clone(), f.params.as_slice(), None));
    let methods = types.flat_map(|typ| {
        typ.methods.iter().filter(|m| !m.sanitized).map(move |m| {
            let receiver = (!m.is_static && opaque_types.contains(&typ.name)).then_some(typ.name.as_str());
            (format!("{}.{}", typ.name, m.name), m.params.as_slice(), receiver)
        })
    });
    for (item, params, receiver) in free.chain(methods) {
        if params.iter().any(|p| p.sanitized) {
            continue;
        }
        let handles: Vec<(&ParamDef, &str)> = params
            .iter()
            .filter_map(|p| match &p.ty {
                TypeRef::Named(name) if opaque_types.contains(name) => Some((p, name.as_str())),
                _ => None,
            })
            .collect();
        for (param, type_name) in handles.iter().filter(|(p, _)| p.is_ref && p.is_mut) {
            let name = &param.name;
            anyhow::ensure!(
                mutex_types.contains(*type_name),
                "`{item}` takes `{name}: &mut {type_name}`, but `{type_name}` has no `&mut self` method, so bindings \
                 share it immutably. Exclude `{item}` or give `{type_name}` a `&mut self` method."
            );
            let others = handles.iter().filter(|(_, other)| other == type_name).count();
            anyhow::ensure!(
                may_alias || (others == 1 && receiver != Some(*type_name)),
                "`{item}` takes `{name}: &mut {type_name}` beside another `{type_name}`, and a caller could pass one \
                 object as both. Exclude `{item}` from the binding."
            );
        }
    }
    Ok(())
}

/// Rustler shares every handle behind a read guard, so a `&mut T` handle parameter never compiled.
pub(crate) fn reject_rustler_mut_handles(
    function: &str,
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
) -> anyhow::Result<()> {
    for p in params.iter().filter(|p| p.is_mut && !p.sanitized) {
        if let TypeRef::Named(name) = &p.ty {
            anyhow::ensure!(
                !opaque_types.contains(name),
                "`{function}` takes `{}: &mut {name}`, which the Rustler binding does not support for an \
                 opaque handle. Exclude it from the binding.",
                p.name
            );
        }
    }
    Ok(())
}

/// The path generated wrappers call `func` by.
pub(crate) fn core_function_path(func: &FunctionDef, core_import: &str) -> String {
    let path = func.rust_path.replace('-', "_");
    if path.starts_with(core_import) {
        path
    } else {
        format!("{core_import}::{}", func.name)
    }
}

/// A trait bridge wrapper `code`, whose call of `core_fn_path` borrows each handle beside the bridge
/// parameter at `bridge_index` as a plain function does, and whose mutex-held return is wrapped.
pub(crate) fn lock_bridge_function(
    code: String,
    core_fn_path: &str,
    func: &FunctionDef,
    bridge_index: usize,
    mutex_types: &AHashSet<String>,
    tokio_types: &AHashSet<String>,
) -> anyhow::Result<String> {
    let mut code = code;
    if let TypeRef::Named(name) = &func.return_type
        && mutex_types.contains(name)
    {
        let mutex = if tokio_types.contains(name) {
            "tokio::sync::Mutex"
        } else {
            "std::sync::Mutex"
        };
        code = code.replace("Arc::new(val)", &format!("Arc::new({mutex}::new(val))"));
    }
    let opening = format!("{core_fn_path}(");
    let Some(start) = find_expression(&code, &opening) else {
        return Ok(code);
    };
    let mut depth = 0usize;
    let end = code[start..].char_indices().find_map(|(at, c)| {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + at + 1);
                }
            }
            _ => {}
        }
        None
    });
    let Some(end) = end else { return Ok(code) };
    let mut call = code[start..end].to_owned();
    let params: Vec<ParamDef> = func
        .params
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != bridge_index)
        .map(|(_, p)| p.clone())
        .collect();
    for (index, p) in func.params.iter().enumerate() {
        // A required parameter behind an optional one is optional in the host signature.
        if index != bridge_index && !p.optional && crate::codegen::shared::is_promoted_optional(&func.params, index) {
            let name = &p.name;
            call = replace_expression(
                &call,
                &format!("&{name}.inner"),
                &format!("&{name}.expect(\"'{name}' is required\").inner"),
            );
        }
    }
    let locked = locked_call(call.clone(), &params, mutex_types, None);
    anyhow::ensure!(
        !func.is_async || locked == call,
        "`{}` is an async trait bridge function borrowing a handle with `&mut self` methods, which is not \
         supported. Exclude it from the binding.",
        func.name
    );
    code.replace_range(start..end, &locked);
    Ok(code)
}

/// The expression collecting the turn keys of every mutex-held handle among `params`, after that of
/// the `receiver` handle. `key` names the function that takes a handle's key.
pub(crate) fn turn_keys(
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    key: &str,
    receiver: Option<&str>,
) -> String {
    let own = receiver.map(|handle| format!("Some({key}({handle}))"));
    let keys: Vec<String> = own
        .into_iter()
        .chain(params.iter().filter(|p| p.is_ref).filter_map(|p| {
            let TypeRef::Named(type_name) = &p.ty else { return None };
            let name = &p.name;
            mutex_types.contains(type_name).then(|| {
                if p.optional {
                    format!("{name}.as_ref().map(|v| {key}(&v.inner))")
                } else {
                    format!("Some({key}(&{name}.inner))")
                }
            })
        }))
        .collect();
    format!("[{}].into_iter().flatten().collect()", keys.join(", "))
}

/// [`locked_call`] for a host whose synchronous exports must not wait for the `busy` types.
///
/// One argument alone locks in place. Otherwise every handle, the method receiver among them, is
/// locked before the call: types in name order, and the handles of one type, which can be the same
/// object, together. `receiver` is the type of the method receiver and whether it is borrowed
/// mutably. A mutably borrowed receiver passed as an argument too must be refused first, by
/// [`same_object_checks`].
pub(crate) fn locked_call_refusing(
    call: String,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
    busy: BusyHandles<'_>,
) -> String {
    lock_call(call, params, mutex_types, receiver, Locking::Sync(busy))
}

fn lock_call(
    mut call: String,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
    locking: Locking<'_>,
) -> String {
    let borrowed = borrowed_handles(&call, params, mutex_types);
    if borrowed.is_empty() {
        return call;
    }
    let taken: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    let mut statements = String::new();

    // A consumed receiver is a clone: take it before the arguments are locked, one may be it.
    let cloned = RECEIVERS
        .iter()
        .map(|(spelling, _)| format!("{spelling}.clone()"))
        .find(|spelling| find_expression(&call, spelling).is_some());
    if let Some(spelling) = cloned {
        let local = fresh_name("owned_receiver", &taken);
        statements.push_str(&format!("let {local} = {spelling}; "));
        call = replace_expression(&call, &spelling, &local);
    }
    let own = receiver.and_then(|(type_name, is_mut)| {
        let (spelling, handle) = RECEIVERS
            .iter()
            .find(|(spelling, _)| find_expression(&call, spelling).is_some())?;
        Some((type_name, *spelling, *handle, is_mut))
    });
    let inline = match (borrowed.as_slice(), own) {
        ([argument], None) => locking.inline(argument),
        _ => None,
    };
    if let Some(replacement) = inline {
        call = replace_expression(&call, &borrowed[0].emitted, &replacement);
    } else {
        let mut type_names: Vec<&str> = borrowed.iter().map(|b| b.type_name).collect();
        type_names.extend(own.map(|(type_name, ..)| type_name));
        type_names.sort_unstable();
        type_names.dedup();
        for type_name in type_names {
            let group: Vec<&Borrowed<'_>> = borrowed.iter().filter(|b| b.type_name == type_name).collect();
            let own = own.filter(|(own_type, ..)| *own_type == type_name);
            let base = group.first().map_or("receiver", |first| first.name);
            let handles_local = fresh_name(&format!("{base}_handles"), &taken);
            let guards_local = fresh_name(&format!("{base}_guards"), &taken);
            let borrow = |index: usize| format!("alef_borrow_each({handles_local}, &{guards_local}, {index})");
            let required = |index: usize| format!("{}.expect(\"a required handle\")", borrow(index));
            let mut handles = Vec::new();
            let mut taken_guards: Vec<(String, usize)> = Vec::new();
            if let Some((_, spelling, handle, is_mut)) = own {
                handles.push(format!("Some({handle})"));
                let replacement = if is_mut {
                    let local = fresh_name("receiver_guard", &taken);
                    taken_guards.push((format!("mut {local}"), 0));
                    local
                } else {
                    required(0)
                };
                call = replace_expression(&call, spelling, &replacement);
            }
            for argument in &group {
                let name = argument.name;
                let index = handles.len();
                let handle = if argument.optional {
                    format!("{name}.as_ref().map(|v| &v.inner)")
                } else if argument.emitted.contains(&format!("{name}.expect(")) {
                    format!("Some(&{name}.expect(\"'{name}' is required\").inner)")
                } else {
                    format!("Some(&{name}.inner)")
                };
                handles.push(handle);
                let replacement = if argument.mutable {
                    let local = fresh_name(&format!("{name}_guard"), &taken);
                    taken_guards.push((format!("mut {local}"), index));
                    if argument.optional {
                        format!("{local}.as_deref_mut()")
                    } else {
                        format!("{local}.as_deref_mut().expect(\"a required handle\")")
                    }
                } else if argument.optional {
                    borrow(index)
                } else {
                    required(index)
                };
                call = replace_expression(&call, &argument.emitted, &replacement);
            }
            let lock = locking.lock_each(type_name, &handles_local);
            let mut_kw = if taken_guards.is_empty() { "" } else { "mut " };
            statements.push_str(&format!(
                "let {handles_local} = [{}]; let {mut_kw}{guards_local} = {lock}; ",
                handles.join(", ")
            ));
            for (local, index) in taken_guards {
                let guard = format!("{guards_local}[{index}].take()");
                // The receiver's guard is used in place, so it is unwrapped here.
                let guard = if local.ends_with("receiver_guard") {
                    format!("{guard}.expect(\"a required handle\")")
                } else {
                    guard
                };
                statements.push_str(&format!("let {local} = {guard}; "));
            }
        }
    }
    if statements.is_empty() {
        call
    } else {
        // A bare block would not parse before a method call at the start of a statement.
        format!("std::convert::identity({{ {statements}{call} }})")
    }
}

/// The statements refusing a call whose `&mut self` receiver is also one of its arguments, which no
/// lock can serve. `error` builds the host's error from a message. Empty when no parameter can name
/// the receiver.
pub(crate) fn same_object_checks(
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver_type: &str,
    handle: &str,
    error: impl Fn(&str) -> String,
) -> String {
    let mut checks = String::new();
    for p in params.iter().filter(|p| p.is_ref && !p.is_mut) {
        if p.original_type.as_deref().is_some_and(|ty| ty.contains("Arc<")) {
            continue;
        }
        let (ty, optional) = match &p.ty {
            TypeRef::Optional(inner) => (inner.as_ref(), true),
            ty => (ty, p.optional),
        };
        if !matches!(ty, TypeRef::Named(name) if name == receiver_type && mutex_types.contains(name)) {
            continue;
        }
        let name = &p.name;
        let same = if optional {
            format!("{name}.as_ref().is_some_and(|v| std::sync::Arc::ptr_eq({handle}, &v.inner))")
        } else {
            format!("std::sync::Arc::ptr_eq({handle}, &{name}.inner)")
        };
        let error = error(&format!("{name} is the object the method is called on"));
        checks.push_str(&format!("if {same} {{ return Err({error}); }}\n    "));
    }
    checks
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

#[cfg(test)]
mod tests {
    use super::*;

    fn handle(name: &str, type_name: &str, mutable: bool) -> ParamDef {
        ParamDef {
            name: name.to_owned(),
            ty: TypeRef::Named(type_name.to_owned()),
            is_ref: true,
            is_mut: mutable,
            ..ParamDef::default()
        }
    }

    fn rejection(params: Vec<ParamDef>, may_alias: bool) -> Option<String> {
        let function = FunctionDef {
            name: "reset".to_owned(),
            params,
            ..FunctionDef::default()
        };
        let opaque: AHashSet<String> = ["Counter".to_owned(), "Gauge".to_owned()].into();
        let mutex: AHashSet<String> = ["Counter".to_owned()].into();
        reject_unsupported_mut_handles([&function].into_iter(), [].into_iter(), &opaque, &mutex, may_alias)
            .err()
            .map(|error| error.to_string())
    }

    #[test]
    fn should_reject_a_mutable_borrow_of_a_handle_that_is_shared_immutably() {
        let message = rejection(vec![handle("gauge", "Gauge", true)], false).expect("rejected");
        assert!(message.starts_with("`reset` takes `gauge: &mut Gauge`, but `Gauge` has no `&mut self` method"));
    }

    #[test]
    fn should_reject_a_mutable_borrow_beside_a_handle_that_could_be_the_same_object() {
        let params = vec![handle("from", "Counter", true), handle("to", "Counter", false)];
        let message = rejection(params.clone(), false).expect("rejected");
        assert!(message.contains("a caller could pass one object as both"));
        assert_eq!(rejection(params, true), None);
    }

    #[test]
    fn should_accept_a_lone_mutable_borrow_of_a_locked_handle() {
        let params = vec![handle("counter", "Counter", true), handle("gauge", "Gauge", false)];
        assert_eq!(rejection(params, false), None);
    }
}
