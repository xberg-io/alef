use crate::backends::ffi::template_env;
use crate::core::backend::Backend;

#[test]
fn generated_registry_uses_typed_generational_tokens() {
    let source = template_env::render("handle_registry.rs.jinja", crate::alef_context! {});

    assert!(source.contains("type AlefHandle = u64"));
    assert!(source.contains("generation: u32"));
    assert!(source.contains("Box<dyn std::any::Any + Send>"));
    assert!(source.contains("downcast_ref::<T>()"));
    assert!(source.contains("downcast_mut::<T>()"));
    assert!(source.contains("slot.generation = next_generation"));
    assert!(source.contains("slot.value.take()"));
    assert!(!source.contains("const ALEF_INVALID_HANDLE_ERROR"));
    syn::parse_file(&source).expect("generated handle registry must parse as Rust");
}

#[test]
fn registry_does_not_reconstruct_boxes_from_host_values() {
    let source = template_env::render("handle_registry.rs.jinja", crate::alef_context! {});

    assert!(!source.contains("Box::from_raw"));
    assert!(!source.contains("unsafe"));
}

#[test]
fn registry_rejects_stale_forged_and_wrong_type_handles() {
    let mut source = String::from("const ALEF_INVALID_HANDLE_ERROR: i32 = 4;\nfn set_last_error(_: i32, _: &str) {}\n");
    let mut registry = template_env::render("handle_registry.rs.jinja", crate::alef_context! {});
    let serialized_start = registry
        .find("struct SerializedHandle")
        .expect("serialized helper start");
    let core_registry_resume = registry[serialized_start..]
        .find("fn with_handle")
        .map(|offset| serialized_start + offset)
        .expect("core registry helpers resume");
    registry.replace_range(serialized_start..core_registry_resume, "");
    source.push_str(&registry);
    source.push_str(
        r#"
fn main() {
    let first = insert_handle(String::from("sample")).expect("insert");
    assert_eq!(with_handle::<String, _>(first, |value| value.len()).expect("borrow"), 6);
    assert!(matches!(with_handle::<u64, _>(first, |_| ()), Err(HandleError::WrongType)));
    remove_handle::<String>(first).expect("remove");
    assert!(matches!(with_handle::<String, _>(first, |_| ()), Err(HandleError::StaleGeneration)));
    assert!(matches!(remove_handle::<String>(first), Err(HandleError::StaleGeneration)));
    assert!(matches!(with_handle::<String, _>(u64::MAX, |_| ()), Err(HandleError::UnknownSlot)));
    assert!(matches!(with_handle::<String, _>(0, |_| ()), Err(HandleError::InvalidZero)));
    let second = insert_handle(String::from("next")).expect("reuse");
    assert_ne!(first, second);
    let third = insert_handle(7_u64).expect("second type");
    let poisoned = insert_handle(String::from("poisoned")).expect("insert");
    assert!(std::panic::catch_unwind(|| {
        with_handle_mut::<String, _>(poisoned, |_| panic!("poison the value mutex")).unwrap();
    }).is_err());
    assert!(matches!(take_handle::<String>(poisoned), Err(HandleError::RegistryPoisoned)));
    assert!(matches!(take_handle::<String>(poisoned), Err(HandleError::RegistryPoisoned)));
    remove_handle::<String>(poisoned).expect("caller still owns the poisoned handle");

    let aliased = [
        HandleRequest { handle: second, expected_type: std::any::TypeId::of::<String>() },
        HandleRequest { handle: second, expected_type: std::any::TypeId::of::<String>() },
    ];
    assert!(matches!(acquire_handles(&aliased), Err(HandleError::AliasedHandle)));
    let partial = [
        HandleRequest { handle: second, expected_type: std::any::TypeId::of::<String>() },
        HandleRequest { handle: u64::MAX, expected_type: std::any::TypeId::of::<u64>() },
    ];
    assert!(acquire_handles(&partial).is_err());
    assert_eq!(with_handle::<String, _>(second, Clone::clone).expect("not consumed"), "next");
    let forward = [
        HandleRequest { handle: second, expected_type: std::any::TypeId::of::<String>() },
        HandleRequest { handle: third, expected_type: std::any::TypeId::of::<u64>() },
    ];
    let reverse = [
        HandleRequest { handle: third, expected_type: std::any::TypeId::of::<u64>() },
        HandleRequest { handle: second, expected_type: std::any::TypeId::of::<String>() },
    ];
    let forward_values = acquire_handles(&forward).expect("forward acquisition");
    let reverse_values = acquire_handles(&reverse).expect("reverse acquisition");
    assert_eq!(forward_values.iter().map(|(handle, _)| *handle).collect::<Vec<_>>(), reverse_values.iter().map(|(handle, _)| *handle).collect::<Vec<_>>());
}

"#,
    );
    let directory = tempfile::tempdir().expect("temporary directory");
    let source_path = directory.path().join("registry.rs");
    let binary_path = directory.path().join("registry-test");
    std::fs::write(&source_path, source).expect("write harness");
    let compile = std::process::Command::new("rustc")
        .current_dir(directory.path())
        .args(["--edition=2024", "-o"])
        .arg(&binary_path)
        .arg(&source_path)
        .output()
        .expect("run rustc");
    assert!(compile.status.success(), "{}", String::from_utf8_lossy(&compile.stderr));
    let run = std::process::Command::new(&binary_path)
        .current_dir(directory.path())
        .output()
        .expect("run registry harness");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

#[test]
fn a_busy_entry_never_stalls_the_registry_and_can_be_freed_under_a_running_call() {
    let mut source = String::from("const ALEF_INVALID_HANDLE_ERROR: i32 = 4;\nfn set_last_error(_: i32, _: &str) {}\n");
    let mut registry = template_env::render("handle_registry.rs.jinja", crate::alef_context! {});
    let serialized_start = registry
        .find("struct SerializedHandle")
        .expect("serialized helper start");
    let core_registry_resume = registry[serialized_start..]
        .find("fn with_handle")
        .map(|offset| serialized_start + offset)
        .expect("core registry helpers resume");
    registry.replace_range(serialized_start..core_registry_resume, "");
    source.push_str(&registry);
    source.push_str(
        r#"
fn main() {
    let busy = insert_handle(String::from("held")).expect("insert");
    let entry = handle_registry().lock().unwrap().get(busy).expect("entry");
    let running_call = entry.lock().unwrap();

    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let acquired = acquire_handles(&[HandleRequest { handle: busy, expected_type: std::any::TypeId::of::<String>() }]);
        sender.send(acquired.is_ok()).unwrap();
    });
    assert_eq!(
        receiver.recv_timeout(std::time::Duration::from_secs(5)),
        Ok(true),
        "acquiring a handle whose entry lock is held must not wait for that lock"
    );

    let other = insert_handle(7_u64).expect("the registry stays usable while a call is running");
    assert_eq!(with_handle::<u64, _>(other, |value| *value).expect("borrow"), 7);
    assert!(matches!(
        acquire_handles(&[HandleRequest { handle: busy, expected_type: std::any::TypeId::of::<u64>() }]),
        Err(HandleError::WrongType)
    ));
    assert!(matches!(remove_handle::<u64>(busy), Err(HandleError::WrongType)));

    assert!(
        matches!(remove_handle::<String>(busy), Ok(())),
        "freeing a handle a call still holds must not wait while holding the registry"
    );
    drop(running_call);
    drop(entry);
    assert!(matches!(with_handle::<String, _>(busy, |_| ()), Err(HandleError::StaleGeneration)));
    assert!(matches!(remove_handle::<String>(busy), Err(HandleError::StaleGeneration)));
}
"#,
    );
    let directory = tempfile::tempdir().expect("temporary directory");
    let source_path = directory.path().join("busy.rs");
    let binary_path = directory.path().join("busy-test");
    std::fs::write(&source_path, source).expect("write harness");
    let compile = std::process::Command::new("rustc")
        .current_dir(directory.path())
        .args(["--edition=2024", "-o"])
        .arg(&binary_path)
        .arg(&source_path)
        .output()
        .expect("run rustc");
    assert!(compile.status.success(), "{}", String::from_utf8_lossy(&compile.stderr));
    let run = std::process::Command::new(&binary_path)
        .current_dir(directory.path())
        .output()
        .expect("run busy-entry harness");
    assert!(
        run.status.success(),
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

fn run_registry_main(name: &str, main_body: &str) {
    let mut source = String::from("const ALEF_INVALID_HANDLE_ERROR: i32 = 4;\nfn set_last_error(_: i32, _: &str) {}\n");
    let mut registry = template_env::render("handle_registry.rs.jinja", crate::alef_context! {});
    let serialized_start = registry
        .find("struct SerializedHandle")
        .expect("serialized helper start");
    let core_registry_resume = registry[serialized_start..]
        .find("fn with_handle")
        .map(|offset| serialized_start + offset)
        .expect("core registry helpers resume");
    registry.replace_range(serialized_start..core_registry_resume, "");
    source.push_str(&registry);
    source.push_str("\nfn main() {\n");
    source.push_str(main_body);
    source.push_str("\n}\n");
    let directory = tempfile::tempdir().expect("temporary directory");
    let source_path = directory.path().join(format!("{name}.rs"));
    let binary_path = directory.path().join(name);
    std::fs::write(&source_path, source).expect("write harness");
    let compile = std::process::Command::new("rustc")
        .current_dir(directory.path())
        .args(["--edition=2024", "-o"])
        .arg(&binary_path)
        .arg(&source_path)
        .output()
        .expect("run rustc");
    assert!(compile.status.success(), "{}", String::from_utf8_lossy(&compile.stderr));
    let run = std::process::Command::new(&binary_path)
        .current_dir(directory.path())
        .output()
        .expect("run registry harness");
    assert!(
        run.status.success(),
        "{}{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn freeing_a_handle_during_a_call_defers_the_drop_until_the_call_returns() {
    run_registry_main(
        "deferred-free",
        r#"
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;

    struct Counted(Arc<AtomicUsize>);
    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let request = |handle| [HandleRequest { handle, expected_type: std::any::TypeId::of::<Counted>() }];

    let drops = Arc::new(AtomicUsize::new(0));
    let handle = insert_handle(Counted(drops.clone())).expect("insert");

    let (started_tx, started_rx) = mpsc::channel();
    let (finish_tx, finish_rx) = mpsc::channel::<()>();
    let call_drops = drops.clone();
    let call = std::thread::spawn(move || {
        let values = acquire_handles(&request(handle)).expect("acquire");
        let guard = values[0].1.lock().unwrap();
        assert!(guard.downcast_ref::<Counted>().is_some());
        started_tx.send(()).unwrap();
        finish_rx.recv().unwrap();
        assert_eq!(call_drops.load(Ordering::SeqCst), 0, "the object must stay alive for the whole call");
        assert!(guard.downcast_ref::<Counted>().is_some(), "and stay usable");
        drop(guard);
        drop(values);
    });
    started_rx.recv_timeout(Duration::from_secs(5)).expect("the call started");

    let (freed_tx, freed_rx) = mpsc::channel();
    std::thread::spawn(move || freed_tx.send(remove_handle::<Counted>(handle).is_ok()).unwrap());
    assert_eq!(
        freed_rx.recv_timeout(Duration::from_secs(5)),
        Ok(true),
        "freeing during a call must return promptly and succeed"
    );
    assert_eq!(drops.load(Ordering::SeqCst), 0, "the running call still owns the object");

    assert!(matches!(acquire_handles(&request(handle)), Err(HandleError::StaleGeneration)));
    assert!(matches!(with_handle::<Counted, _>(handle, |_| ()), Err(HandleError::StaleGeneration)));
    assert!(matches!(remove_handle::<Counted>(handle), Err(HandleError::StaleGeneration)), "double free");
    let reused = insert_handle(7_u8).expect("the slot is reusable");
    assert_ne!(reused, handle);
    assert!(matches!(with_handle::<Counted, _>(handle, |_| ()), Err(HandleError::StaleGeneration)));

    finish_tx.send(()).unwrap();
    call.join().unwrap();
    assert_eq!(drops.load(Ordering::SeqCst), 1, "the object is dropped once, when the call lets go");

    let idle = insert_handle(Counted(drops.clone())).expect("insert");
    remove_handle::<Counted>(idle).expect("free an idle handle");
    assert_eq!(drops.load(Ordering::SeqCst), 2, "an idle handle is dropped by the free itself");
    "#,
    );
}

#[test]
fn acquisition_rejects_aliases_and_never_locks_an_entry_under_the_registry_lock() {
    let source = template_env::render("handle_registry.rs.jinja", crate::alef_context! {});

    let acquire = source.split("fn acquire_handles").nth(1).expect("acquisition helper");
    let acquire = acquire.split("\nfn ").next().expect("acquisition helper body");
    assert!(acquire.contains("ordered.windows(2)"), "duplicate-token check");
    assert_eq!(
        acquire.matches(".lock()").count(),
        1,
        "only the registry lock may be taken here: waiting on an entry lock while holding it \
         stalls every other handle operation, including a cancel token's own cancel call:\n{acquire}"
    );
    assert!(source.contains("ordered.sort_by_key(|request| request.handle)"));
    assert!(source.contains("HandleError::AliasedHandle"));
}

#[test]
fn opaque_type_exports_use_scalar_handles_and_parse() {
    let mut resource = crate::core::ir::TypeDef {
        name: "Resource".into(),
        is_opaque: true,
        ..Default::default()
    };
    resource.methods.push(crate::core::ir::MethodDef {
        name: "label".into(),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        cfg: None,
        return_type: crate::core::ir::TypeRef::String,
        ..Default::default()
    });
    let api = crate::core::ir::ApiSurface {
        crate_name: "sample".into(),
        types: vec![resource],
        ..Default::default()
    };
    let config = super::common::sample_config();
    let files = super::super::FfiBackend
        .generate_bindings(&api, &config)
        .expect("FFI generation");
    let lib = files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated Rust library");
    let cbindgen = files
        .iter()
        .find(|file| file.path.ends_with("cbindgen.toml"))
        .expect("cbindgen config");

    syn::parse_file(&lib.content).expect("ordinary opaque handle exports must parse");
    assert!(lib.content.contains("this: AlefHandle"), "{}", lib.content);
    assert!(
        lib.content.contains("locked_handle_ptr::<my_lib::Resource"),
        "{}",
        lib.content
    );
    assert!(
        cbindgen.content.contains("typedef uint64_t MY_LIBResource;"),
        "{}",
        cbindgen.content
    );
    assert!(!lib.content.contains("Box::from_raw(this)"), "{}", lib.content);
}

#[test]
fn generated_calls_acquire_all_handles_before_use_or_owned_take() {
    use crate::core::ir::{FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

    let mut resource = TypeDef {
        name: "Resource".into(),
        is_opaque: true,
        ..Default::default()
    };
    resource.methods.push(MethodDef {
        name: "merge".into(),
        receiver: Some(ReceiverKind::Owned),
        cfg: None,
        params: vec![ParamDef {
            name: "other".into(),
            ty: TypeRef::Named("Resource".into()),
            is_ref: true,
            ..Default::default()
        }],
        ..Default::default()
    });
    let context = TypeDef {
        name: "Context".into(),
        is_opaque: true,
        ..Default::default()
    };
    let function = FunctionDef {
        name: "compare".into(),
        rust_path: "my_lib::compare".into(),
        params: vec![
            ParamDef {
                name: "left".into(),
                ty: TypeRef::Named("Resource".into()),
                is_ref: true,
                ..Default::default()
            },
            ParamDef {
                name: "context".into(),
                ty: TypeRef::Optional(Box::new(TypeRef::Named("Context".into()))),
                optional: true,
                is_ref: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let api = crate::core::ir::ApiSurface {
        crate_name: "sample".into(),
        types: vec![resource, context],
        functions: vec![function],
        ..Default::default()
    };
    let files = super::super::FfiBackend
        .generate_bindings(&api, &super::common::sample_config())
        .expect("FFI generation");
    let source = &files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated Rust library")
        .content;

    syn::parse_file(source).unwrap_or_else(|error| panic!("multi-handle wrappers must parse: {error}\n{source}"));
    let free_function = source.split("fn my_lib_compare").nth(1).expect("free function wrapper");
    assert!(free_function.contains("left: AlefHandle"), "{free_function}");
    assert!(free_function.contains("context: AlefHandle"), "{free_function}");
    let acquisition = free_function
        .find("acquire_handles")
        .expect("free-function acquisition");
    let conversion = free_function
        .find("locked_handle_ptr::<my_lib::Resource>")
        .expect("free-function conversion");
    assert!(acquisition < conversion, "{free_function}");

    // A non-optional param request (`left`) and an optional one (`context`) must both build
    // into `__alef_requests` without `Vec::with_capacity(n)` immediately followed by `.push()`
    // calls -- that shape trips `clippy::vec_init_then_push`, a hard compile error under a
    // consumer's `perf = deny`. Confirm the acquisition block actually appears (above) before
    // trusting the absence checks below -- an absence assertion is worthless against a fixture
    // that emitted nothing.
    assert!(
        free_function.contains("Some(HandleRequest { handle: left,"),
        "{free_function}"
    );
    assert!(
        free_function.contains("if context != 0 { Some(HandleRequest { handle: context,")
            && free_function.contains("}) } else { None }"),
        "{free_function}"
    );
    assert!(
        free_function.contains(".into_iter()") && free_function.contains(".flatten()"),
        "{free_function}"
    );
    assert!(
        !free_function.contains("__alef_requests.push("),
        "must not build __alef_requests via .push():\n{free_function}"
    );
    assert!(
        !source.contains("Vec<HandleRequest> = Vec::with_capacity("),
        "must not pre-size __alef_requests for a push sequence:\n{source}"
    );

    let owned_method = source
        .split("fn my_lib_resource_merge")
        .nth(1)
        .expect("owned method wrapper");
    assert!(owned_method.contains("this: AlefHandle"), "{owned_method}");
    let alias_check = owned_method.find("request.handle == this").expect("owned alias check");
    let owned_take = owned_method
        .find("take_handle::<my_lib::Resource>")
        .expect("owned take");
    assert!(alias_check < owned_take, "{owned_method}");
    // An owned receiver is acquired separately via `take_handle` (checked above via
    // `owned_take`), not added to `__alef_requests` itself -- only the borrowed `other`
    // parameter becomes a request entry, checked for aliasing against `this` afterwards.
    assert!(
        owned_method.contains("Some(HandleRequest { handle: other,"),
        "{owned_method}"
    );
    assert!(
        !owned_method.contains("__alef_requests.push("),
        "must not build __alef_requests via .push():\n{owned_method}"
    );
}

#[test]
fn borrowed_types_keep_owned_lifecycle_and_accessor_exports() {
    use crate::core::ir::{FieldDef, FunctionDef, MethodDef, ParamDef, TypeDef, TypeRef};

    let borrowed = TypeDef {
        name: "BorrowedNode".into(),
        rust_path: "sample_lib::BorrowedNode".into(),
        has_lifetime_params: true,
        has_serde: true,
        fields: vec![FieldDef {
            name: "attributes".into(),
            ty: TypeRef::String,
            ..FieldDef::default()
        }],
        methods: vec![
            MethodDef {
                name: "into_owned".into(),
                return_type: TypeRef::Named("BorrowedNode".into()),
                receiver: Some(crate::core::ir::ReceiverKind::Owned),
                cfg: None,
                ..MethodDef::default()
            },
            MethodDef {
                name: "with_owned_attributes".into(),
                return_type: TypeRef::Named("BorrowedNode".into()),
                is_static: true,
                ..MethodDef::default()
            },
        ],
        ..TypeDef::default()
    };
    let defaultable = |name: &str| TypeDef {
        name: name.into(),
        rust_path: format!("sample_lib::{name}"),
        has_lifetime_params: true,
        has_serde: true,
        methods: vec![MethodDef {
            name: "default".into(),
            return_type: TypeRef::Named(name.into()),
            is_static: true,
            returns_ref: true,
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    };
    let owner = TypeDef {
        name: "Document".into(),
        rust_path: "sample_lib::Document".into(),
        fields: vec![FieldDef {
            name: "node".into(),
            ty: TypeRef::Named("BorrowedNode".into()),
            ..FieldDef::default()
        }],
        ..TypeDef::default()
    };
    let inspect = FunctionDef {
        name: "inspect".into(),
        rust_path: "sample_lib::inspect".into(),
        params: vec![ParamDef {
            name: "node".into(),
            ty: TypeRef::Named("BorrowedNode".into()),
            is_ref: true,
            ..ParamDef::default()
        }],
        ..FunctionDef::default()
    };
    let owned_default = |name: &str, return_type: &str| FunctionDef {
        name: name.into(),
        rust_path: format!("sample_lib::{name}"),
        return_type: TypeRef::Named(return_type.into()),
        ..FunctionDef::default()
    };
    let borrowed_default = FunctionDef {
        name: "borrowed_options_default".into(),
        rust_path: "sample_lib::borrowed_options_default".into(),
        return_type: TypeRef::Named("RenderOptions".into()),
        returns_ref: true,
        ..FunctionDef::default()
    };
    let api = crate::core::ir::ApiSurface {
        crate_name: "sample".into(),
        types: vec![
            borrowed,
            owner,
            defaultable("RenderOptions"),
            defaultable("PreprocessOptions"),
        ],
        functions: vec![
            inspect,
            owned_default("conversion_options_default", "RenderOptions"),
            owned_default("preprocessing_options_default", "PreprocessOptions"),
            borrowed_default,
        ],
        ..Default::default()
    };
    let files = super::super::FfiBackend
        .generate_bindings(&api, &super::common::sample_config())
        .expect("FFI generation");
    let source = &files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated Rust library")
        .content;

    syn::parse_file(source).expect("borrowed-type owned exports must parse");
    assert!(source.contains("my_lib_borrowed_node_from_json"), "{source}");
    assert!(source.contains("my_lib_borrowed_node_to_json"), "{source}");
    assert!(source.contains("my_lib_borrowed_node_free"), "{source}");
    assert!(source.contains("my_lib_borrowed_node_attributes"), "{source}");
    assert!(source.contains("my_lib_borrowed_node_into_owned"), "{source}");
    assert!(
        source.contains("my_lib_borrowed_node_with_owned_attributes"),
        "{source}"
    );
    assert!(source.contains("my_lib_render_options_default"), "{source}");
    assert!(source.contains("my_lib_preprocess_options_default"), "{source}");
    assert!(source.contains("my_lib_conversion_options_default"), "{source}");
    assert!(source.contains("my_lib_preprocessing_options_default"), "{source}");
    assert!(!source.contains("my_lib_borrowed_options_default"), "{source}");
    assert!(
        source.contains("SerializedHandle<sample_lib::BorrowedNode<'static>>"),
        "borrowed contexts must use a Send snapshot wrapper:\n{source}"
    );
    assert!(source.contains("insert_serialized_handle(&val)"), "{source}");
    assert!(source.contains("insert_serialized_handle(&result)"), "{source}");
    assert!(source.contains("serde_json::from_str(&snapshot.json)"), "{source}");
    assert!(
        source.contains("fn my_lib_borrowed_node_into_owned(")
            && source.contains("take_handle::<SerializedHandle<sample_lib::BorrowedNode<'static>>>(this)")
            && source.contains("match insert_serialized_handle(&result)"),
        "owned methods must consume and replace typed snapshots:\n{source}"
    );
    assert!(
        !source.contains("insert_handle(val)"),
        "the non-Send borrowed value itself must never enter the registry:\n{source}"
    );
    assert!(!source.contains("my_lib_document_node"), "{source}");
    assert!(!source.contains("my_lib_inspect"), "{source}");
}

#[test]
fn owned_receiver_alias_check_has_concrete_request_type() {
    let source = crate::backends::ffi::template_env::render(
        "handle_acquisition.rs.jinja",
        crate::alef_context! {
            has_requests => false,
            requests => "",
            fail_ret => "return 0;",
            owned_handle => "this",
        },
    );

    assert!(
        source.contains("let mut __alef_requests: Vec<HandleRequest> = Vec::new()"),
        "{source}"
    );
}

/// Every generated `*_free` guarded its `remove_handle` call with a nested `if` whose outer
/// block held nothing else. In edition 2024 — which the generated crates use —
/// `clippy::collapsible_if` reaches that shape through let-chains, so it is a build failure
/// for a consumer compiling the FFI crate under `-D warnings`. The guard must be one
/// let-chain. ~keep
#[test]
fn generated_free_functions_guard_remove_handle_with_a_let_chain() {
    let files = super::super::FfiBackend
        .generate_bindings(&super::common::sample_api(), &super::common::sample_config())
        .expect("FFI generation");
    let source = &files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated Rust library")
        .content;

    syn::parse_file(source).unwrap_or_else(|error| panic!("free wrappers must parse: {error}\n{source}"));
    // Confirm the fixture actually emits a free wrapper before trusting the absence check. ~keep
    assert!(
        source.contains("_free(handle: AlefHandle)"),
        "fixture must emit at least one handle-free wrapper:\n{source}"
    );
    assert!(
        source.contains("    if handle != 0\n        && let Err(error) = remove_handle::<"),
        "free wrappers must guard remove_handle with a let-chain:\n{source}"
    );
    assert!(
        !source.contains("    if handle != 0 {\n        if let Err(error) = remove_handle::<"),
        "clippy::collapsible_if: the free guard must not stay a nested if:\n{source}"
    );
}

#[test]
fn generated_ffi_lib_rs_carries_the_handle_abi_stamp() {
    let files = super::super::FfiBackend
        .generate_bindings(&super::common::sample_api(), &super::common::sample_config())
        .expect("FFI generation");
    let lib = files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated Rust library");

    assert!(
        lib.content.contains("type AlefHandle = u64"),
        "fixture must actually contain the handle representation being stamped"
    );
    crate::backends::ffi::handle_abi_stamp::assert_stamped_before_hashing(&lib.content, "ffi lib.rs");
}

/// Compile the registry and last-error runtime together with `body`, then run it.
fn run_with_runtime(body: &str) {
    let last_error = template_env::render(
        "last_error.jinja",
        crate::alef_context! {
            prefix => "smp",
            builtin_prefix => "",
            error_code_impls => Vec::<String>::new(),
            has_error_code_impls => false,
            taxonomy => Vec::<String>::new(),
            no_error_code => 0,
            conversion_error_code => 1,
            unknown_error_code => 2,
            panic_error_code => 3,
            invalid_handle_error_code => 4,
            cancelled_error_code => 5,
            invalid_argument_error_code => 6,
            invalid_json_error_code => 7,
        },
    );
    let mut registry = template_env::render("handle_registry.rs.jinja", crate::alef_context! {});
    let start = registry
        .find("struct SerializedHandle")
        .expect("serialized helper start");
    let resume = registry[start..]
        .find("fn with_handle")
        .map(|offset| start + offset)
        .expect("core registry helpers resume");
    registry.replace_range(start..resume, "");
    let source = format!(
        "#![allow(dead_code)]\nuse std::cell::RefCell;\nuse std::ffi::{{c_char, CString}};\n{last_error}\n{registry}\n{body}"
    );

    let directory = tempfile::tempdir().expect("temporary directory");
    let source_path = directory.path().join("shared_handle.rs");
    let binary_path = directory.path().join("shared-handle-test");
    std::fs::write(&source_path, source).expect("write harness");
    let compile = std::process::Command::new("rustc")
        .current_dir(directory.path())
        .args(["--edition=2024", "-o"])
        .arg(&binary_path)
        .arg(&source_path)
        .output()
        .expect("run rustc");
    assert!(compile.status.success(), "{}", String::from_utf8_lossy(&compile.stderr));
    let run = std::process::Command::new(&binary_path)
        .current_dir(directory.path())
        .output()
        .expect("run shared-handle harness");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

#[test]
fn calls_on_a_shared_clone_handle_overlap_and_a_reused_slot_changes_generation() {
    let typ = crate::core::ir::TypeDef {
        name: "Client".to_string(),
        rust_path: "my_crate::Client".to_string(),
        is_clone: true,
        ..Default::default()
    };
    let method = crate::core::ir::MethodDef {
        name: "wait".to_string(),
        return_type: crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..Default::default()
    };
    let none = ahash::AHashSet::new();
    let clone_types = ahash::AHashSet::from_iter(["Client".to_string()]);
    let wrapper = super::super::functions::gen_method_wrapper(
        &typ,
        &method,
        "smp",
        "my_crate",
        &ahash::AHashMap::new(),
        &none,
        &none,
        &clone_types,
    );

    // `wait` returns only once two calls are inside it at the same time.
    run_with_runtime(&format!(
        r#"
mod my_crate {{
    #[derive(Clone)]
    pub struct Client {{
        pub gate: std::sync::Arc<std::sync::Barrier>,
    }}

    impl Client {{
        pub fn wait(&self) -> u32 {{
            self.gate.wait();
            7
        }}
    }}
}}

{wrapper}

fn main() {{
    let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
    let handle = insert_handle(my_crate::Client {{ gate: gate.clone() }}).expect("insert");
    let (sender, receiver) = std::sync::mpsc::channel();
    for _ in 0..2 {{
        let sender = sender.clone();
        std::thread::spawn(move || {{
            // SAFETY: the export takes a scalar handle and no pointers.
            sender.send(unsafe {{ smp_client_wait(handle) }}).expect("send");
        }});
    }}
    for _ in 0..2 {{
        assert_eq!(
            receiver.recv_timeout(std::time::Duration::from_secs(10)),
            Ok(7),
            "a call on a shared handle waited for the other one"
        );
    }}

    remove_handle::<my_crate::Client>(handle).expect("free");
    let reused = insert_handle(my_crate::Client {{ gate }}).expect("reuse");
    assert_eq!(reused & 0xffff_ffff, handle & 0xffff_ffff, "the freed slot must be reused");
    assert_ne!(reused >> 32, handle >> 32, "a reused slot must carry a new generation");
}}
"#
    ));
}
