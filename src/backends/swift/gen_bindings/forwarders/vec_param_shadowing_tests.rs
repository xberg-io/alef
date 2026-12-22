//! A vector parameter must not be shadowed by the builder's own local: the closure that fills
//! a `RustVec` iterates the caller's array by name, so a local called after that name would make
//! it iterate the vector under construction.

use super::*;
use crate::core::ir::{FunctionDef, ParamDef};

fn forwarder_for(param_name: &str, ty: TypeRef, optional: bool) -> String {
    let func = FunctionDef {
        name: "consume".to_string(),
        rust_path: "sample::consume".to_string(),
        params: vec![ParamDef {
            name: param_name.to_string(),
            ty,
            optional,
            ..ParamDef::default()
        }],
        return_type: TypeRef::Unit,
        ..FunctionDef::default()
    };
    let known: HashSet<String> = HashSet::new();
    let client_class_names: HashSet<String> = HashSet::new();
    let mut out = String::new();
    emit_single_free_function_forwarder(
        &func,
        "consume",
        &known,
        EnumParamTypes {
            all: &known,
            unit: &known,
        },
        FreeFunctionForwarderContext {
            handle_returned_types: &HashSet::new(),
            error_type_name: "MyLibError",
            client_class_names: &client_class_names,
            owned_vector_types: &HashSet::new(),
        },
        &mut out,
    );
    out
}

#[test]
fn vec_parameters_named_v_are_not_shadowed_by_the_builder_local() {
    for ty in [
        TypeRef::Vec(Box::new(TypeRef::String)),
        TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U8))),
        TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U32))),
    ] {
        let out = forwarder_for("v", ty.clone(), false);
        assert!(!out.contains("let v = RustVec"), "{ty:?} shadows parameter `v`:\n{out}");
        assert!(out.contains("for "), "{ty:?} builds no vector:\n{out}");
    }
}
