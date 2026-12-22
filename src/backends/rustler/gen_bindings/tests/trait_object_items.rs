//! A `dyn Trait` can only reach Rust through a trait bridge. Without one, an item taking or
//! returning it named a resource type that is never declared, so the NIF crate did not compile.

use super::{test_api, test_config};
use crate::backends::rustler::RustlerBackend;
use crate::core::backend::Backend;
use crate::core::ir::{FunctionDef, MethodDef, ParamDef, TypeDef, TypeRef};

fn trait_param() -> ParamDef {
    ParamDef {
        name: "tokenizer".to_string(),
        ty: TypeRef::Named("Tokenizer".to_string()),
        ..ParamDef::default()
    }
}

#[test]
fn items_taking_an_unbridged_trait_object_are_not_bound() {
    let mut api = test_api();
    api.types.push(TypeDef {
        name: "Tokenizer".to_string(),
        is_trait: true,
        is_opaque: true,
        ..TypeDef::default()
    });
    api.types.push(TypeDef {
        name: "Registry".to_string(),
        rust_path: "my_lib::Registry".to_string(),
        is_opaque: true,
        methods: vec![MethodDef {
            name: "register".to_string(),
            params: vec![trait_param()],
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    });
    api.functions.push(FunctionDef {
        name: "use_tokenizer".to_string(),
        rust_path: "my_lib::use_tokenizer".to_string(),
        params: vec![trait_param()],
        return_type: TypeRef::Unit,
        ..FunctionDef::default()
    });

    let mut files = RustlerBackend
        .generate_bindings(&api, &test_config())
        .expect("generate bindings");
    files.extend(
        RustlerBackend
            .generate_public_api(&api, &test_config())
            .expect("generate public api"),
    );

    for file in files {
        for name in ["use_tokenizer", "registry_register", "ResourceArc<Tokenizer>"] {
            assert!(
                !file.content.contains(name),
                "{}:\n{}",
                file.path.display(),
                file.content
            );
        }
    }
}
