//! The `#[pymethods]` entry of one enum method.
//!
//! Every argument is converted before the core call, so a value that cannot be converted raises
//! instead of reaching the method as something else.

use super::value_members::MethodEnv;
use crate::backends::pyo3::enum_methods::{Arg, Binding, Leaf, Receiver, Returned};
use crate::codegen::generators::binding_helpers::{gen_call_args, resolve_err_conv, wrap_return_with_mutex_mapped};
use crate::codegen::generators::enum_has_data_variants;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{EnumDef, ParamDef, TypeRef};

/// Local names the body uses, chosen so that no parameter can take them.
const VALUE: &str = "__value";

pub(super) fn enum_method(enum_def: &EnumDef, binding: &Binding<'_>, core_path: &str, env: &MethodEnv<'_>) -> String {
    let method = binding.method;
    let core_import = env.cfg.core_import;
    let required = required_after_optional(&method.params);

    let mut params = Vec::new();
    let mut prelude = String::new();
    let mut call_args = Vec::new();
    let mut signature = Vec::new();
    for ((param, arg), required) in method.params.iter().zip(&binding.args).zip(&required) {
        let name = &param.name;
        let ty = binding_type(param, arg, env.mapper);
        let defaulted = arg.optional || *required;
        params.push(if defaulted {
            format!("{name}: Option<{ty}>")
        } else {
            format!("{name}: {ty}")
        });
        signature.push(if defaulted {
            format!("{name}=None")
        } else {
            name.clone()
        });
        // Python demands a default here; the Rust parameter has none, so `None` is refused. ~keep
        if *required {
            prelude.push_str(&format!(
                "let {name} = {name}.ok_or_else(|| pyo3::exceptions::PyTypeError::new_err(\
                 \"missing required argument '{name}'\"))?;\n        "
            ));
        }
        let (conversion, argument) = convert_arg(param, arg, core_import, env);
        prelude.push_str(&conversion);
        call_args.push(argument);
    }

    let is_data = enum_has_data_variants(enum_def);
    let receiver = match (binding.receiver, is_data) {
        (Receiver::Static, _) => None,
        (Receiver::Ref, true) if !method.is_async => Some("&self.inner".to_string()),
        (Receiver::Owned, true) if !method.is_async => Some("self.inner.clone()".to_string()),
        (receiver, _) => {
            let mutable = if receiver == Receiver::Mutate { "mut " } else { "" };
            let source = if is_data {
                "self.inner.clone()".to_string()
            } else {
                format!("{core_path}::from(self.clone())")
            };
            prelude.push_str(&format!("let {mutable}{VALUE} = {source};\n        "));
            Some(match receiver {
                Receiver::Ref => format!("&{VALUE}"),
                Receiver::Mutate => format!("&mut {VALUE}"),
                _ => VALUE.to_string(),
            })
        }
    };

    let arguments: Vec<String> = receiver.into_iter().chain(call_args).collect();
    let function = format!("{core_path}::{}", method.name);
    let call = format!("{function}({})", arguments.join(", "));
    let error = method
        .error_type
        .as_ref()
        .map(|error| resolve_err_conv(env.cfg, Some(error)));

    let converted = convert_result(enum_def, binding, env);
    let mutated = binding.returned == Returned::Mutated;
    let unit = method.return_type == TypeRef::Unit && !mutated;
    // A `PyDict` and a text conversion need the interpreter or can fail. ~keep
    let fallible = converted.fallible || error.is_some() || prelude.contains('?');
    let borrowed = method.returns_ref || method.returns_cow;
    let detach = !method.is_async && !borrowed && method.name != "new" && method.name != "default";
    let needs_py = method.is_async || detach || binding.returned == Returned::Dict;

    let mut body = prelude;
    let mut return_type = converted.ty;
    if method.is_async {
        body.push_str(&async_block(
            &call,
            error.as_deref(),
            &return_type,
            &converted.expr,
            converted.fallible,
            unit,
            mutated,
        ));
        return_type = "PyResult<pyo3::Bound<'py, pyo3::types::PyAny>>".to_string();
    } else {
        let call = match (detach, arguments.is_empty()) {
            (false, _) => call,
            (true, true) => format!("py.detach({function})"),
            (true, false) => format!("py.detach(|| {call})"),
        };
        let error = error.unwrap_or_default();
        let question = if error.is_empty() { "" } else { "?" };
        let identity = converted.expr == "result" && !mutated && !unit;
        let tail = if identity {
            match (error.is_empty(), fallible) {
                (false, _) => format!("{call}{error}"),
                (true, true) => format!("Ok({call})"),
                (true, false) => call,
            }
        } else {
            let bind = if unit || mutated { "" } else { "let result = " };
            body.push_str(&format!("{bind}{call}{error}{question};\n        "));
            match (converted.fallible, fallible) {
                (true, _) => converted.expr,
                (false, true) if unit => "Ok(())".to_string(),
                (false, true) => format!("Ok({})", converted.expr),
                (false, false) if unit => String::new(),
                (false, false) => converted.expr,
            }
        };
        body.push_str(&tail);
        if fallible {
            return_type = format!("PyResult<{return_type}>");
        }
    }

    let lifetime = match (needs_py, method.is_async, binding.returned) {
        (true, true, _) | (true, _, Returned::Dict) => "<'py>",
        _ => "",
    };
    let mut head = Vec::new();
    if binding.receiver != Receiver::Static {
        head.push("&self".to_string());
    }
    if needs_py {
        let py = if lifetime.is_empty() { "'_" } else { "'py" };
        head.push(format!("py: Python<{py}>"));
    }
    head.extend(params);

    let mut out = String::new();
    if let Some(cfg) = &method.cfg {
        out.push_str(&format!("\n    #[cfg({cfg})]"));
    }
    if binding.receiver == Receiver::Static {
        out.push_str("\n    #[staticmethod]");
    }
    let exported = crate::core::keywords::python_ident(&method.name);
    if exported != method.name {
        out.push_str(&format!("\n    #[pyo3(name = \"{exported}\")]"));
    }
    out.push_str(
        "\n    #[allow(clippy::too_many_arguments, clippy::missing_errors_doc, clippy::should_implement_trait)]",
    );
    if env.cfg.needs_signature {
        out.push_str(&format!("\n    #[pyo3(signature = ({}))]", signature.join(", ")));
    }
    let returns = if return_type == "()" {
        String::new()
    } else {
        format!(" -> {return_type}")
    };
    out.push_str(&format!(
        "\n    pub fn {}{lifetime}({}){returns} {{\n        {body}\n    }}\n",
        method.name,
        head.join(", ")
    ));
    out
}

/// Which parameters have no Rust `Option` but follow one, so Python gives them a default.
fn required_after_optional(params: &[ParamDef]) -> Vec<bool> {
    (0..params.len())
        .map(|index| !params[index].optional && crate::codegen::shared::is_promoted_optional(params, index))
        .collect()
}

/// The type PyO3 extracts, without the `Option`.
fn binding_type(param: &ParamDef, arg: &Arg<'_>, mapper: &dyn TypeMapper) -> String {
    let element = match arg.leaf {
        Leaf::Plain => {
            return match &param.ty {
                TypeRef::Optional(inner) => mapper.map_type(inner),
                other => mapper.map_type(other),
            };
        }
        Leaf::Char => "char".to_string(),
        Leaf::Path => "std::path::PathBuf".to_string(),
        Leaf::Json => "String".to_string(),
        Leaf::Map(..) => "pyo3::Bound<'_, pyo3::types::PyDict>".to_string(),
        Leaf::FieldlessEnum(e) | Leaf::DataEnum(e) => format!("pyo3::PyRef<'_, {}>", e.name),
        Leaf::Struct(t) | Leaf::Opaque(t) => format!("pyo3::PyRef<'_, {}>", t.name),
    };
    if arg.list { format!("Vec<{element}>") } else { element }
}

/// Whether the converted value is the `Arc` the wrapper holds rather than the core value.
fn is_shared(arg: &Arg<'_>) -> bool {
    match arg.leaf {
        Leaf::Opaque(_) => true,
        Leaf::DataEnum(e) => !e.is_clone,
        _ => false,
    }
}

/// The statements turning a parameter into the core value, and the argument passing it.
fn convert_arg(param: &ParamDef, arg: &Arg<'_>, core_import: &str, env: &MethodEnv<'_>) -> (String, String) {
    let name = &param.name;
    if matches!(arg.leaf, Leaf::Plain) {
        let argument = gen_call_args(std::slice::from_ref(param), env.opaque_types);
        return (String::new(), argument);
    }
    // `__item` names one element; the closure result is the core value. ~keep
    let element = match arg.leaf {
        Leaf::Plain | Leaf::Char | Leaf::Path => None,
        Leaf::Json => Some(
            "serde_json::from_str(&__item).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))"
                .to_string(),
        ),
        Leaf::Map(key, value) => {
            let key = env.mapper.map_type(key);
            let value_type = env.mapper.map_type(value);
            Some(format!(
                "__item.iter().map(|(key, item)| {{ let key = key.extract::<{key}>()?; \
                 Ok((key, item.extract::<{value_type}>()?)) }}).collect::<PyResult<Vec<_>>>()\
                 .map(|entries| entries.into_iter().collect())"
            ))
        }
        Leaf::FieldlessEnum(e) => Some(format!(
            "{}::from((*__item).clone())",
            crate::codegen::conversions::core_enum_path(e, core_import)
        )),
        Leaf::Struct(t) => Some(format!(
            "{}::from((*__item).clone())",
            crate::codegen::conversions::core_type_path(t, core_import)
        )),
        Leaf::DataEnum(_) => Some("__item.inner.clone()".to_string()),
        Leaf::Opaque(_) if param.is_ref && !arg.list => Some("__item.inner.clone()".to_string()),
        Leaf::Opaque(_) => Some("(*__item.inner).clone()".to_string()),
    };
    let fallible = matches!(arg.leaf, Leaf::Json | Leaf::Map(..));
    let conversion = element.map_or_else(String::new, |element| {
        let converted = match (arg.optional, arg.list, fallible) {
            (false, false, false) => format!("{{ let __item = {name}; {element} }}"),
            (false, false, true) => format!("{{ let __item = {name}; {element} }}?"),
            (true, false, false) => format!("{name}.map(|__item| {element})"),
            (true, false, true) => format!("{name}.map(|__item| {element}).transpose()?"),
            (false, true, _) => format!("{name}.into_iter().map(|__item| {element}).collect::<Vec<_>>()"),
            (true, true, _) => {
                format!("{name}.map(|list| list.into_iter().map(|__item| {element}).collect::<Vec<_>>())")
            }
        };
        format!("let {name} = {converted};\n        ")
    });
    let argument = match (param.is_ref, arg.optional) {
        (false, _) => name.clone(),
        (true, false) => format!("&{name}"),
        (true, true) if arg.list || matches!(arg.leaf, Leaf::Path) || is_shared(arg) => format!("{name}.as_deref()"),
        (true, true) => format!("{name}.as_ref()"),
    };
    (conversion, argument)
}

/// The body of an `async` method: the converted arguments move into the future.
fn async_block(
    call: &str,
    error: Option<&str>,
    return_type: &str,
    expr: &str,
    fallible: bool,
    unit: bool,
    mutated: bool,
) -> String {
    let error = error.map_or_else(String::new, |error| format!("{error}?"));
    let bind = if unit || mutated { "" } else { "let result = " };
    // A future's `()` reaches Python as an empty tuple, not `None`. ~keep
    let tail = if unit {
        "Ok(None::<()>)".to_string()
    } else {
        let question = if fallible { "?" } else { "" };
        format!("let converted: {return_type} = {expr}{question};\n            Ok(converted)")
    };
    format!(
        "pyo3_async_runtimes::tokio::future_into_py(py, async move {{\n            \
         {bind}{call}.await{error};\n            {tail}\n        }})"
    )
}

/// What the wrapper returns for a method.
struct Converted {
    ty: String,
    /// The expression converting `result`.
    expr: String,
    /// The expression is a `PyResult`.
    fallible: bool,
}

fn convert_result(enum_def: &EnumDef, binding: &Binding<'_>, env: &MethodEnv<'_>) -> Converted {
    let method = binding.method;
    let optional = matches!(method.return_type, TypeRef::Optional(_));
    let wrap = |ty: &str| {
        if optional {
            format!("Option<{ty}>")
        } else {
            ty.to_string()
        }
    };
    let infallible = |ty: String, expr: String| Converted {
        ty,
        expr,
        fallible: false,
    };
    let fallible = |ty: &str, one: &str| Converted {
        ty: wrap(ty),
        expr: if optional {
            format!("result.map(|value| {one}).transpose()")
        } else {
            format!("{{ let value = result; {one} }}")
        },
        fallible: true,
    };
    match binding.returned {
        Returned::Mutated => infallible(enum_def.name.clone(), format!("{}::from({VALUE})", enum_def.name)),
        Returned::Char => infallible(wrap("char"), "result".to_string()),
        Returned::Copied => {
            let list = match &method.return_type {
                TypeRef::Optional(inner) => inner.as_ref(),
                other => other,
            };
            let copy = if matches!(list, TypeRef::Vec(element) if **element == TypeRef::String) {
                "value.iter().map(ToString::to_string).collect()"
            } else {
                "value.to_vec()"
            };
            let expr = if optional {
                format!("result.map(|value| {copy})")
            } else {
                format!("{{ let value = result; {copy} }}")
            };
            let element = match list {
                TypeRef::Vec(element) => env.mapper.map_type(element),
                other => env.mapper.map_type(other),
            };
            infallible(wrap(&format!("Vec<{element}>")), expr)
        }
        Returned::Path => fallible(
            "String",
            "value.to_str().map(str::to_string).ok_or_else(|| \
             pyo3::exceptions::PyValueError::new_err(\"the path is not valid UTF-8\"))",
        ),
        Returned::Json => fallible(
            "String",
            "serde_json::to_string(&value).map_err(|e| pyo3::exceptions::PyRuntimeError::new_err(e.to_string()))",
        ),
        Returned::Dict => fallible(
            "pyo3::Bound<'py, pyo3::types::PyDict>",
            "{ let dict = pyo3::types::PyDict::new(py); for (key, item) in value.iter() { \
             pyo3::types::PyDictMethods::set_item(&dict, key, item)?; } Ok::<_, pyo3::PyErr>(dict) }",
        ),
        Returned::Value => {
            let source = crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap(
                "result",
                &method.return_newtype_wrapper,
            );
            let expr = wrap_return_with_mutex_mapped(
                &source,
                &method.return_type,
                &enum_def.name,
                env.opaque_types,
                env.mutex_types,
                false,
                method.returns_ref,
                method.returns_cow,
                env.mapper,
            );
            infallible(env.mapper.map_type(&method.return_type), expr)
        }
    }
}
