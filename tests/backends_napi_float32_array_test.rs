//! Regression coverage for `Vec<f32>` crossing the NAPI boundary as `Float32Array`.
//!
//! Before this change a `Vec<f32>` was mapped to `Vec<f64>`/`Array<number>`: struct fields,
//! parameters and returns all widened every element to a JS double and crossed one element at a
//! time. These tests pin the generated Rust declarations, both `From` conversions and the `.d.ts`
//! surface. `Vec<u16>`/`Vec<u8>` are asserted unchanged so the promotion stays scoped to f32.

use alef::backends::napi::NapiBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::*;

fn f32_vec() -> TypeRef {
    TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F32)))
}

fn optional_f32_vec() -> TypeRef {
    TypeRef::Optional(Box::new(f32_vec()))
}

fn nested_f32_vec() -> TypeRef {
    TypeRef::Vec(Box::new(f32_vec()))
}

fn make_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn make_param(name: &str, ty: TypeRef, optional: bool, is_ref: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional,
        default: None,
        sanitized: false,
        typed_default: None,
        is_ref,
        is_mut: false,
        newtype_wrapper: None,
        original_type: None,
        map_is_ahash: false,
        map_key_is_cow: false,
        vec_inner_is_ref: false,
        map_is_btree: false,
        core_wrapper: CoreWrapper::None,
    }
}

fn make_function(name: &str, params: Vec<ParamDef>, return_type: TypeRef, returns_ref: bool) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        params,
        return_type,
        returns_ref,
        is_async: false,
        error_type: None,
        ..Default::default()
    }
}

fn config() -> alef::core::config::ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["node"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.node]
package_name = "test-lib"
"#,
    )
    .unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn api() -> ApiSurface {
    let embedding = make_field("embedding", f32_vec(), false);
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Embedding".to_string(),
            rust_path: "test_lib::Embedding".to_string(),
            fields: vec![
                embedding,
                make_field("maybe_embedding", f32_vec(), true),
                make_field("batched", nested_f32_vec(), false),
                make_field(
                    "indices",
                    TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U16))),
                    false,
                ),
                make_field("content", TypeRef::Bytes, false),
            ],
            ..Default::default()
        }],
        functions: vec![
            make_function(
                "embed",
                vec![make_param("embedding", f32_vec(), false, false)],
                f32_vec(),
                false,
            ),
            make_function(
                "score",
                vec![make_param("embedding", f32_vec(), false, true)],
                f32_vec(),
                true,
            ),
            make_function(
                "calibrate",
                vec![make_param("embedding", f32_vec(), true, false)],
                optional_f32_vec(),
                false,
            ),
        ],
        ..Default::default()
    }
}

fn generated() -> (String, String) {
    let files = NapiBackend.generate_bindings(&api(), &config()).unwrap();
    let names: Vec<String> = files.iter().map(|f| f.path.display().to_string()).collect();
    let rust = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .unwrap_or_else(|| panic!("no lib.rs in {names:?}"))
        .content
        .clone();
    let dts_files = NapiBackend.generate_type_stubs(&api(), &config()).unwrap();
    let dts = dts_files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("index.d.ts"))
        .unwrap_or_else(|| panic!("no index.d.ts in stub output"))
        .content
        .clone();
    (rust, dts)
}

#[test]
fn struct_field_crosses_as_float32_array_both_directions() {
    let (rust, _) = generated();
    assert!(
        rust.contains("pub embedding: napi::bindgen_prelude::Float32Array,"),
        "the required Vec<f32> field must be a Float32Array; old output was `pub embedding: Vec<f64>,`:\n{rust}"
    );
    assert!(
        rust.contains("pub maybe_embedding: Option<napi::bindgen_prelude::Float32Array>,"),
        "an optional Vec<f32> field must be Option<Float32Array>; old output was `Option<Vec<f64>>`:\n{rust}"
    );
    assert!(
        rust.contains("pub batched: Vec<napi::bindgen_prelude::Float32Array>,"),
        "a Vec<Vec<f32>> field must be Vec<Float32Array>; old output was `Vec<Vec<f64>>`:\n{rust}"
    );
    assert!(
        rust.contains("pub indices: Vec<u16>,"),
        "Vec<u16> must stay an Array-style numeric Vec:\n{rust}"
    );
    assert!(
        rust.contains("pub content: JsBytes,"),
        "bytes must stay on the JsBytes path:\n{rust}"
    );
    assert!(
        rust.contains("embedding: val.embedding.into()"),
        "core -> binding must build a Float32Array, not widen each element:\n{rust}"
    );
    assert!(
        rust.contains("embedding: val.embedding.to_vec()"),
        "binding -> core must take the Float32Array's f32 slice, not cast f64 elements:\n{rust}"
    );
    assert!(
        rust.contains("maybe_embedding: val.maybe_embedding.map(Into::into)"),
        "an optional Vec<f32> field must map into Option<Float32Array>:\n{rust}"
    );
    assert!(
        rust.contains("maybe_embedding: val.maybe_embedding.map(|v| v.to_vec())"),
        "an optional Float32Array field must map into Option<Vec<f32>>:\n{rust}"
    );
    assert!(
        rust.contains("impl Clone for JsEmbedding")
            && rust.contains("embedding: napi::bindgen_prelude::Float32Array::new(self.embedding.to_vec())")
            && rust.contains("impl Default for JsEmbedding"),
        "Float32Array is not Clone/Default, so the struct needs hand-written impls:\n{rust}"
    );
}

#[test]
fn function_parameter_and_return_cross_as_float32_array() {
    let (rust, _) = generated();
    assert!(
        rust.contains(
            "pub fn embed(embedding: napi::bindgen_prelude::Float32Array) -> napi::bindgen_prelude::Float32Array"
        ),
        "an owned Vec<f32> param and return must be Float32Array; old output was `Vec<f64>` both ways:\n{rust}"
    );
    assert!(
        rust.contains("embedding.to_vec()"),
        "an owned Float32Array parameter must reach the core Vec<f32> through to_vec():\n{rust}"
    );
    assert!(
        rust.contains(".map(|val| (val).into())") || rust.contains("-> napi::bindgen_prelude::Float32Array"),
        "a Vec<f32> return must convert into a Float32Array:\n{rust}"
    );
    assert!(
        rust.contains(
            "pub fn score(embedding: napi::bindgen_prelude::Float32Array) -> napi::bindgen_prelude::Float32Array"
        ),
        "a borrowed &[f32] param and return must be Float32Array;\
         old output was `Vec<f64>` with an `_f32` element-wise conversion:\n{rust}"
    );
    assert!(
        rust.contains("score(&embedding)"),
        "a borrowed core parameter must be passed as &Float32Array (deref to &[f32]):\n{rust}"
    );
    assert!(
        rust.contains("score(&embedding).to_vec().into()"),
        "a borrowed &[f32] return must copy into a Float32Array:\n{rust}"
    );
}

#[test]
fn optional_function_parameter_and_return_cross_as_float32_array() {
    let (rust, _) = generated();
    assert!(
        rust.contains("embedding: Option<napi::bindgen_prelude::Float32Array>")
            && rust.contains("-> Option<napi::bindgen_prelude::Float32Array>"),
        "an optional Vec<f32> must cross as Option<Float32Array> both ways;\
         old output was `Option<Vec<f64>>`:\n{rust}"
    );
    assert!(
        rust.contains("embedding.map(|v| v.to_vec())"),
        "an optional owned parameter must map into Vec<f32>:\n{rust}"
    );
}

#[test]
fn dts_declares_float32_array_for_struct_fields_and_functions() {
    let (_, dts) = generated();
    assert!(
        dts.contains("readonly embedding: Float32Array"),
        "the struct field must be declared Float32Array; old output was `readonly embedding: Array<number>`:\n{dts}"
    );
    assert!(
        dts.contains("readonly maybeEmbedding?: Float32Array"),
        "an optional struct field must be declared `?: Float32Array`; old output was `Array<number>`:\n{dts}"
    );
    assert!(
        dts.contains("readonly batched: Array<Float32Array>"),
        "a Vec<Vec<f32>> field must be declared Array<Float32Array>:\n{dts}"
    );
    assert!(
        dts.contains("embed(embedding: Float32Array): Float32Array"),
        "a free function must declare Float32Array in both directions;\
         old output was `Array<number>`:\n{dts}"
    );
    assert!(
        dts.contains("readonly indices: Array<number>"),
        "Vec<u16> must keep the Array<number> declaration:\n{dts}"
    );
}
