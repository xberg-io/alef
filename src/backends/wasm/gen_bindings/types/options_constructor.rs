//! `[crates.wasm] options_constructors`: a type with a `Default` is constructed from one object.
//!
//! The constructor starts from the type's `Default` and assigns every property of the object
//! through the class's own JS setter, so each value is converted exactly as an assignment would
//! be and an omitted property keeps the Rust default. ~keep

use super::*;
use crate::core::ir::ApiSurface;

const APPLY_FN: &str = "alef_wasm_apply_options";

const APPLY_FN_SOURCE: &str = r#"/// Assign every property of `options` to `value` through its JS setters. `null` and `undefined`
/// leave the default. Unknown properties are rejected.
fn alef_wasm_apply_options<T>(value: T, options: &wasm_bindgen::JsValue, keys: &[&str]) -> Result<T, wasm_bindgen::JsValue>
where
    T: Into<wasm_bindgen::JsValue> + wasm_bindgen::convert::TryFromJsValue,
{
    let fail = |message: &str| wasm_bindgen::JsValue::from(js_sys::Error::new(message));
    if !options.is_object() {
        return Err(fail("options must be an object"));
    }
    let target: wasm_bindgen::JsValue = value.into();
    let object: &js_sys::Object = wasm_bindgen::JsCast::unchecked_ref(options);
    for key in js_sys::Object::keys(object).iter() {
        let name = key.as_string().unwrap_or_default();
        if !keys.contains(&name.as_str()) {
            return Err(fail(&format!("unknown option `{name}`")));
        }
        let item = js_sys::Reflect::get(options, &key)?;
        if item.is_undefined() || item.is_null() {
            continue;
        }
        js_sys::Reflect::set(&target, &key, &alef_wasm_option_value(item)?)?;
    }
    T::try_from_js_value(target).map_err(|_| fail("options could not be applied"))
}

/// A setter takes ownership of the class values in an array, so hand it copies.
fn alef_wasm_option_value(value: wasm_bindgen::JsValue) -> Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue> {
    if !js_sys::Array::is_array(&value) {
        return Ok(value);
    }
    let copies = js_sys::Array::new();
    for item in js_sys::Array::from(&value).iter() {
        let method = if item.is_object() {
            js_sys::Reflect::get(&item, &wasm_bindgen::JsValue::from_str("copyForTransfer"))?
        } else {
            wasm_bindgen::JsValue::UNDEFINED
        };
        match wasm_bindgen::JsCast::dyn_ref::<js_sys::Function>(&method) {
            Some(copy) => copies.push(&copy.call0(&item)?),
            None => copies.push(&item),
        };
    }
    Ok(copies.into())
}
"#;

/// The fields that have a setter on the generated class, as the generator's accessor loop picks them.
fn option_fields<'a>(typ: &'a TypeDef, exclude_types: &'a [String]) -> impl Iterator<Item = &'a FieldDef> {
    shared::binding_fields(&typ.fields)
        .filter(|field| !super::super::field_references_excluded_type(&field.ty, exclude_types))
        .filter(|field| !crate::codegen::private_accessors::is_private_accessor_field(typ, field))
}

/// The TypeScript name of the object `typ`'s constructor takes.
fn options_type_name(class: &str) -> String {
    format!("{class}Init")
}

pub(super) fn gen_options_constructor(typ: &TypeDef, prefix: &str) -> String {
    let class = format!("{prefix}{}", typ.name);
    let options = options_type_name(&class);
    format!(
        "#[wasm_bindgen(constructor)]\n\
         pub fn new(options: Option<Alef{options}>) -> Result<{class}, JsValue> {{\n    \
         let value = <{class} as ::core::default::Default>::default();\n    \
         match options {{\n        \
         Some(options) => {APPLY_FN}(value, &wasm_bindgen::JsValue::from(options), ALEF_{keys}_KEYS),\n        \
         None => Ok(value),\n    \
         }}\n}}",
        keys = options.to_uppercase()
    )
}

/// The imported type of the constructor argument, its TypeScript declaration and the accepted keys.
pub(super) fn gen_options_type(
    typ: &TypeDef,
    mapper: &WasmMapper,
    exclude_types: &[String],
    wrapper_enum_names: &AHashSet<String>,
) -> String {
    let class = format!("{}{}", mapper.prefix, typ.name);
    let options = options_type_name(&class);
    let mut keys = Vec::new();
    let mut picked = Vec::new();
    let mut enums = Vec::new();
    for field in option_fields(typ, exclude_types) {
        let name = to_node_name(&field.name);
        keys.push(format!("\"{name}\""));
        let inner = match &field.ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            ty => ty,
        };
        // A getter returns a unit enum as a string; its setter takes the enum. ~keep
        match inner {
            TypeRef::Named(enum_name) if wrapper_enum_names.contains(enum_name) => {
                enums.push(format!("{name}?: {}{enum_name} | null;", mapper.prefix));
            }
            _ => picked.push(format!("'{name}'")),
        }
    }
    let picked = if picked.is_empty() {
        "never".to_string()
    } else {
        picked.join(" | ")
    };
    let mut declaration = format!("export type {options} = Partial<Pick<{class}, {picked}>>");
    if !enums.is_empty() {
        declaration.push_str(&format!(" & {{ {} }}", enums.join(" ")));
    }
    declaration.push(';');
    let constant = options.to_uppercase();
    format!(
        "#[wasm_bindgen(typescript_custom_section)]\n\
         const ALEF_TS_{constant}: &str = r#\"{declaration}\"#;\n\n\
         const ALEF_{constant}_KEYS: &[&str] = &[{keys}];\n\n\
         #[wasm_bindgen]\nextern \"C\" {{\n    #[wasm_bindgen(typescript_type = \"{options}\")]\n    \
         pub type Alef{options};\n}}",
        keys = keys.join(", ")
    )
}

/// Append the helper the options constructors call, after checking their TypeScript names are free.
pub(in crate::backends::wasm::gen_bindings) fn declare_options_support(
    mut content: String,
    api: &ApiSurface,
    prefix: &str,
) -> anyhow::Result<String> {
    if !content.contains(APPLY_FN) {
        return Ok(content);
    }
    let taken: AHashSet<&str> = api
        .types
        .iter()
        .map(|typ| typ.name.as_str())
        .chain(api.enums.iter().map(|enum_def| enum_def.name.as_str()))
        .collect();
    for name in &taken {
        let options = options_type_name(&format!("{prefix}{name}"));
        if content.contains(&format!("pub type Alef{options};")) && taken.contains(options_type_name(name).as_str()) {
            anyhow::bail!(
                "`[crates.wasm] options_constructors` declares `{options}` for `{name}`, but a type of that name exists"
            );
        }
    }
    content.push('\n');
    content.push_str(APPLY_FN_SOURCE);
    Ok(content)
}
