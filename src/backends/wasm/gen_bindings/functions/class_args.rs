//! Class arguments that leave the caller's handle usable.
//!
//! wasm-bindgen lowers a by-value exported-struct argument through `__destroy_into_raw()`, which
//! nulls the JS object's `__wbg_ptr`: the handle is dead after one call and its next use throws
//! `null pointer passed to rust`. A required argument is therefore taken as `&Wasm{Type}`, which
//! passes the pointer and leaves the object alive (`async fn`s included, through
//! `LongRefFromWasmAbi`).
//!
//! `Option<&T>` is not a supported wasm-bindgen argument, so an optional argument arrives as an
//! imported JS type whose `typescript_type` is the class name, which keeps the `.d.ts` call shape.
//! The body copies it through the class's `copyForTransfer()` and takes ownership of the copy.
//! The copy is converted with an `instanceof` check, so an object of another class is rejected.
//!
//! Either way the body rebinds the argument to the owned value it read before, so nothing
//! downstream of the signature changes. ~keep

use super::params::wasm_mapped_param_type;
use crate::backends::wasm::type_map::WasmMapper;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ParamDef, TypeRef};
use ahash::AHashSet;
use std::collections::BTreeSet;

const COPY_FN: &str = "alef_wasm_copy_argument";
const OPTIONAL_TYPE_PREFIX: &str = "AlefOptional";

const COPY_FN_SOURCE: &str = r#"/// Copy the value behind an optional class argument, leaving the caller's handle usable.
fn alef_wasm_copy_argument<T>(value: &wasm_bindgen::JsValue, class: &str) -> Result<T, wasm_bindgen::JsValue>
where
    T: wasm_bindgen::convert::TryFromJsValue,
{
    let invalid = || wasm_bindgen::JsValue::from(js_sys::Error::new(&format!("expected an instance of {class}")));
    let method = js_sys::Reflect::get(value, &wasm_bindgen::JsValue::from_str("copyForTransfer"))?;
    let method = wasm_bindgen::JsCast::dyn_into::<js_sys::Function>(method).map_err(|_| invalid())?;
    let copy = method.call0(value)?;
    T::try_from_js_value(copy).map_err(|_| invalid())
}
"#;

/// Signature types and rebinding statements for the parameters of one export.
pub(in crate::backends::wasm) struct ClassArgs<'a> {
    opaque_types: &'a AHashSet<String>,
    mapper: &'a WasmMapper,
    bindings: String,
}

impl<'a> ClassArgs<'a> {
    pub(in crate::backends::wasm) fn new(opaque_types: &'a AHashSet<String>, mapper: &'a WasmMapper) -> Self {
        Self {
            opaque_types,
            mapper,
            bindings: String::new(),
        }
    }

    /// The type `param` takes in the exported signature. `optional` says the signature makes it
    /// omittable; `used` is false when the body never reads it, so nothing is rebound.
    pub(in crate::backends::wasm) fn signature_type(&mut self, param: &ParamDef, optional: bool, used: bool) -> String {
        let mapped = wasm_mapped_param_type(param, self.mapper);
        let (ty, wrapped) = match &param.ty {
            TypeRef::Optional(inner) => (inner.as_ref(), true),
            ty => (ty, false),
        };
        let class = match ty {
            TypeRef::Named(name)
                if self.opaque_types.contains(name.as_str()) || self.mapper.class_types.contains(name.as_str()) =>
            {
                let class = format!("{}{name}", self.mapper.prefix);
                let expected = if wrapped {
                    format!("Option<{class}>")
                } else {
                    class.clone()
                };
                // A `type_overrides` entry or a `JsValue` newtype is not passed as a class. ~keep
                (mapped == expected && self.mapper.named(name) == class.as_str()).then_some((name, class))
            }
            _ => None,
        };
        let Some((name, class)) = class else {
            return if optional { format!("Option<{mapped}>") } else { mapped };
        };
        let ident = &param.name;
        if optional || wrapped {
            if used {
                self.bindings.push_str(&format!(
                    "let {ident}: Option<{class}> = {ident}\n        \
                     .map(|value| {COPY_FN}::<{class}>(&wasm_bindgen::JsValue::from(value), \"{class}\"))\n        \
                     .transpose()?;\n    "
                ));
            }
            format!("Option<{OPTIONAL_TYPE_PREFIX}{class}>")
        } else {
            // An opaque handle is only read through `.inner`, which a borrow already reaches. ~keep
            if used && !self.opaque_types.contains(name.as_str()) {
                self.bindings
                    .push_str(&format!("let {ident}: {class} = {ident}.clone();\n    "));
            }
            format!("&{class}")
        }
    }

    /// Prefix the rebinding statements to `body`. A copy can fail, so an export that could not
    /// fail before returns `Result`; its `.d.ts` signature is the same either way.
    pub(in crate::backends::wasm) fn apply(&self, body: String, return_annotation: String) -> (String, String) {
        let bindings = &self.bindings;
        if !bindings.contains(COPY_FN) || return_annotation.starts_with("Result<") {
            return (format!("{bindings}{body}"), return_annotation);
        }
        (
            format!("{bindings}Ok({{\n    {body}\n    }})"),
            format!("Result<{return_annotation}, JsValue>"),
        )
    }
}

/// Declare the imported argument types and the copy helper that `content` names. A stubbed export
/// takes the argument without copying it, so the two are needed independently.
pub(in crate::backends::wasm) fn declare_class_args(mut content: String) -> String {
    let marker = format!("Option<{OPTIONAL_TYPE_PREFIX}");
    let classes: BTreeSet<String> = content
        .match_indices(&marker)
        .map(|(start, _)| {
            content[start + marker.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect()
        })
        .collect();
    let copies = content.contains(COPY_FN);
    for class in classes {
        content.push_str(&format!(
            "\n#[wasm_bindgen]\nextern \"C\" {{\n    #[wasm_bindgen(typescript_type = \"{class}\")]\n    \
             pub type {OPTIONAL_TYPE_PREFIX}{class};\n}}\n"
        ));
    }
    if copies {
        content.push('\n');
        content.push_str(COPY_FN_SOURCE);
    }
    content
}
