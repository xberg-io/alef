#![allow(clippy::print_stdout, reason = "native fixture artifact and case receipts")]

use super::owned_values_tests::{fixture, prepare, run, write};
use crate::backends::swift::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;
use std::path::Path;

fn input_fixture(root: &Path) -> (ApiSurface, ResolvedCrateConfig) {
    let (_, mut config) = fixture(root);
    config.swift.as_mut().unwrap().initializer_defaults = true;
    let source = root.join("src/lib.rs");
    let mut text = std::fs::read_to_string(&source).unwrap();
    text.push_str(include_str!(
        "../../../../tests/fixtures/swift_owned_inputs/core.rs.txt"
    ));
    write(root, "src/lib.rs", &text);
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();
    assert!(
        api.types
            .iter()
            .any(|ty| ty.name == "OwnedInput" && ty.is_clone && !ty.has_serde)
    );
    assert!(
        api.types
            .iter()
            .any(|ty| ty.name == "MovingInput" && !ty.is_clone && !ty.has_serde)
    );
    (api, config)
}

#[test]
fn owned_vector_forwarders_prepare_distinct_native_values() {
    let root = tempfile::tempdir().unwrap();
    let (api, config) = input_fixture(root.path());
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let facade = &files
        .iter()
        .find(|file| file.path.ends_with("Sources/SampleCore/SampleCore.swift"))
        .unwrap()
        .content;
    assert!(
        facade.contains(r#"public init(retries: UInt32 = 3, label: String = "sample")"#),
        "{facade}"
    );
    assert!(facade.contains("x.__alefOwnedVectorInput()"), "{facade}");
    assert!(
        facade.contains("let _rb_input = input.__alefOwnedVectorInput()"),
        "{facade}"
    );
    assert!(
        facade.contains("let _rb_input = input.map { $0.__alefOwnedVectorInput() }"),
        "{facade}"
    );
    let rust = &files
        .iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .unwrap()
        .content;
    assert!(rust.contains("fn __alef_clone_owned_input"), "{rust}");
    assert!(rust.contains("alef_catch_panic(|| {"), "{rust}");
    assert_eq!(rust.matches("fn alef_catch_panic<T>").count(), 1, "{rust}");
    assert!(
        rust.contains("::std::clone::Clone::clone(&value.0)"),
        "use declared trait Clone, not an inherent clone"
    );
    assert_eq!(
        rust.matches("type OwnedInput;").count(),
        1,
        "declare each native owner once"
    );
    assert!(
        !rust.contains("fn __alef_clone_moving_input"),
        "NonClone is never guessed"
    );
    let guards = &files
        .iter()
        .find(|file| file.path.ends_with("ZSwiftOwnedVectorInputs.swift"))
        .unwrap()
        .content;
    assert_eq!(guards.matches("precondition(isOwned").count(), 2);
    assert!(guards.find("precondition(isOwned").unwrap() < guards.find("return self").unwrap());
}

fn prepare_native_fixture(root: &Path) {
    let (api, config) = input_fixture(root);
    prepare(root, &api, &config);
    write(
        root,
        "probe/main.swift",
        include_str!("../../../../tests/fixtures/swift_owned_inputs/main.swift"),
    );
    write(
        root,
        "Package.swift",
        include_str!("../../../../tests/fixtures/swift_owned_inputs/Package.swift"),
    );
    write(
        root,
        "packages/swift/Sources/RustBridge/OwnershipProbe.swift",
        include_str!("../../../../tests/fixtures/swift_owned_inputs/OwnershipProbe.swift"),
    );
    for task in ["rust", "materialize", "swift-build"] {
        let result = run(root, task, "", task == "materialize");
        assert!(result.success, "{task}: {}\n{}", result.stdout, result.stderr);
    }
}

#[test]
fn borrowed_vector_elements_and_strings_keep_existing_lowering() {
    let root = tempfile::tempdir().unwrap();
    let (mut api, config) = input_fixture(root.path());
    // Single arguments clone too, so only the vector functions stay in this case.
    api.functions.retain(|function| !function.name.starts_with("single_"));
    for function in &mut api.functions {
        if function.name.starts_with("consume_owned_inputs") {
            function.params[0].vec_inner_is_ref = true;
        }
    }
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let guards = &files
        .iter()
        .find(|file| file.path.ends_with("ZSwiftOwnedVectorInputs.swift"))
        .unwrap()
        .content;
    assert!(!guards.contains("extension OwnedInput"));
    assert!(guards.contains("extension MovingInput"));
    let facade = &files
        .iter()
        .find(|file| file.path.ends_with("Sources/SampleCore/SampleCore.swift"))
        .unwrap()
        .content;
    assert!(
        facade.contains("__alefVec.push(value: RustString(s))"),
        "string vectors stay native"
    );
    let rust = &files
        .iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .unwrap()
        .content;
    assert!(!rust.contains("fn __alef_clone_owned_input"));
}

#[test]
#[ignore = "requires SwiftPM and the actual generated native bridge"]
fn owned_vector_inputs_support_repeated_clone_handles_and_checked_moves() {
    let root = tempfile::Builder::new()
        .prefix("alef-owned-inputs-")
        .tempdir()
        .unwrap()
        .keep();
    println!("owned_vector_artifacts={}", root.display());
    prepare_native_fixture(&root);
    for case in [
        "unique",
        "moving-unique",
        "clone-reuse",
        "clone-single-reuse",
        "panic-throws",
        "default-initializer",
        "clone-async-reuse",
        "moving-state",
    ] {
        let result = run(&root, "swift", case, false);
        assert!(
            result.success && result.stdout.contains(&format!("owned_vector_success={case}")),
            "{case}: {}\n{}",
            result.stdout,
            result.stderr
        );
        println!("owned_vector_verified={case}");
    }
}

#[test]
fn dto_and_primitive_vector_inputs_use_typed_element_conversions() {
    let root = tempfile::tempdir().unwrap();
    let (_, mut config) = fixture(root.path());
    config.swift.as_mut().unwrap().client_constructor_body.clear();
    let path = root.path().join("controls.rs");
    write(
        root.path(),
        "controls.rs",
        r#"
        #[derive(serde::Serialize, serde::Deserialize)]
        pub struct PlainDto { pub value: u32 }
        pub fn consume_dtos(inputs: Vec<PlainDto>) -> u32 { inputs.iter().map(|v| v.value).sum() }
        pub fn sum_numbers(inputs: Vec<u32>) -> u32 { inputs.iter().sum() }
    "#,
    );
    let api = crate::extract::extractor::extract(&[path.as_path()], "sample_core", "0.0.0", None).unwrap();
    assert_eq!(api.functions.len(), 2);
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    assert!(
        !files
            .iter()
            .any(|file| file.path.ends_with("ZSwiftOwnedVectorInputs.swift"))
    );
    let facade = &files
        .iter()
        .find(|file| file.path.ends_with("Sources/SampleCore/SampleCore.swift"))
        .unwrap()
        .content;
    // A `Vec<Dto>` crosses the swift-bridge boundary as a typed vector, not as JSON strings.
    assert!(
        facade.contains("RustVec<RustBridge.PlainDto>"),
        "the vector must use the typed bridge element:\n{facade}"
    );
    assert!(
        facade.contains("try item.intoRust()"),
        "each facade DTO must convert through intoRust():\n{facade}"
    );
    assert!(
        !facade.contains("JSONEncoder().encode(item)"),
        "a known DTO is not passed as a JSON string:\n{facade}"
    );
    assert!(facade.contains("RustVec<UInt32>"));
}

#[test]
fn outer_borrow_and_optional_owned_vectors_keep_owned_intermediate_preparation() {
    let root = tempfile::tempdir().unwrap();
    let (_, mut config) = fixture(root.path());
    config.swift.as_mut().unwrap().client_constructor_body.clear();
    write(
        root.path(),
        "controls.rs",
        r#"
        #[derive(Clone)]
        pub struct Input { value: u32 }
        pub fn outer_borrow(inputs: &Vec<Input>) -> usize { inputs.len() }
        pub fn optional_owned(inputs: Option<Vec<Input>>) -> usize { inputs.map_or(0, |v| v.len()) }
    "#,
    );
    let source = root.path().join("controls.rs");
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();
    let outer = &api.functions.iter().find(|f| f.name == "outer_borrow").unwrap().params[0];
    assert!(outer.is_ref && !outer.vec_inner_is_ref && !outer.optional);
    let optional = &api
        .functions
        .iter()
        .find(|f| f.name == "optional_owned")
        .unwrap()
        .params[0];
    assert!(optional.optional && !optional.is_ref && !optional.vec_inner_is_ref);
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let facade = &files
        .iter()
        .find(|file| file.path.ends_with("Sources/SampleCore/SampleCore.swift"))
        .unwrap()
        .content;
    assert_eq!(facade.matches("x.__alefOwnedVectorInput()").count(), 2);
    assert!(facade.contains("inputs.map { xs -> RustVec<Input>"));
}

#[test]
fn method_only_owned_vectors_do_not_claim_free_facade_preparation() {
    let root = tempfile::tempdir().unwrap();
    let (_, mut config) = fixture(root.path());
    config.swift.as_mut().unwrap().client_constructor_body.clear();
    write(
        root.path(),
        "controls.rs",
        r#"
        #[derive(Clone)]
        pub struct Input { value: u32 }
        pub struct Engine { marker: () }
        impl Engine {
            pub fn extract_batch_with_input_options(&self, inputs: Vec<Input>) -> usize { inputs.len() }
        }
    "#,
    );
    let source = root.path().join("controls.rs");
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();
    assert!(api.functions.is_empty());
    assert_eq!(api.types.iter().find(|t| t.name == "Engine").unwrap().methods.len(), 1);
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    assert!(
        !files
            .iter()
            .any(|file| file.path.ends_with("ZSwiftOwnedVectorInputs.swift"))
    );
    let facade = &files
        .iter()
        .find(|file| file.path.ends_with("Sources/SampleCore/SampleCore.swift"))
        .unwrap()
        .content;
    assert!(facade.contains("public typealias Engine = RustBridge.Engine"));
    assert!(!facade.contains("public func extractBatchWithInputOptions"));
    let rust = &files
        .iter()
        .find(|file| file.path.ends_with("rust/src/lib.rs"))
        .unwrap()
        .content;
    assert!(
        rust.contains("inputs: Vec<Input>"),
        "opaque method stays a raw RustVec bridge"
    );
}
