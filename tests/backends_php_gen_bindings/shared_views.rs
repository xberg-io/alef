use super::*;

fn child() -> TypeDef {
    TypeDef {
        name: "Child".to_string(),
        rust_path: "my_lib::Child".to_string(),
        fields: vec![make_field("label", TypeRef::String, false)],
        is_clone: true,
        has_default: true,
        has_serde: true,
        ..Default::default()
    }
}

fn parent() -> TypeDef {
    TypeDef {
        name: "Parent".to_string(),
        rust_path: "my_lib::Parent".to_string(),
        fields: vec![
            make_field(
                "items",
                TypeRef::Vec(Box::new(TypeRef::Named("Child".to_string()))),
                false,
            ),
            make_field("child", TypeRef::Named("Child".to_string()), true),
            make_field("label", TypeRef::String, false),
        ],
        is_clone: true,
        has_default: true,
        has_serde: true,
        ..Default::default()
    }
}

fn generated_lib() -> String {
    let api = ApiSurface {
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![child(), parent()],
        ..Default::default()
    };
    let files = PhpBackend.generate_bindings(&api, &make_config()).unwrap();
    files
        .iter()
        .find(|file| file.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs generated")
        .content
        .clone()
}

/// alef#1044: the class-backed fields get a cached PHP view. The cache is a hidden,
/// `#[serde(skip)]` accelerator, not part of the public or serialized surface.
#[test]
fn class_backed_fields_get_a_skipped_host_object_cache() {
    let content = generated_lib();

    for expected in [
        "#[serde(skip)]\n    pub(crate) __alef_items_view: ::std::cell::RefCell<::std::option::Option<::ext_php_rs::types::Zval>>,",
        "#[serde(skip)]\n    pub(crate) __alef_child_view: ::std::cell::RefCell<::std::option::Option<::ext_php_rs::types::Zval>>,",
    ] {
        assert!(
            content.contains(expected),
            "missing cache declaration `{expected}`;\n{content}"
        );
    }
    assert!(
        !content.contains("__alef_label_view"),
        "a scalar field needs no host-object cache;\n{content}"
    );
    assert!(
        !content.contains("#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]\n#[php_class]\n#[php(name = \"Test\\\\Lib\\\\Parent\")]"),
        "a cached struct replaces the derived Clone with the cache-dropping manual impl;\n{content}"
    );
    assert!(
        content.contains("impl ::core::clone::Clone for Parent {"),
        "the manual Clone is what keeps a clone from sharing the parent's cached view;\n{content}"
    );
}

/// The getter builds the host object once and hands back a refcounted `Zval`; the previous
/// `self.items.clone()` rebuilt every element as a fresh PHP object per read.
#[test]
fn class_backed_getters_return_a_cached_zval() {
    let content = generated_lib();

    for expected in [
        "pub fn get_items(&self) -> ::ext_php_rs::types::Zval",
        "pub fn get_child(&self) -> Option<::ext_php_rs::types::Zval>",
        "if let Some(view) = self.__alef_items_view.borrow().as_ref()",
        "return view.shallow_clone();",
        "IntoZval::into_zval(self.items.clone(), false)",
        "IntoZval::into_zval(value, false)",
    ] {
        assert!(content.contains(expected), "missing `{expected}`;\n{content}");
    }
    assert!(
        !content.contains("pub fn get_items(&self) -> Vec<Child>"),
        "the array getter must not rebuild every element per read;\n{content}"
    );
}

/// The shared `From<core>` generator does not know about the cache fields; alef fills them
/// explicitly. Explicit initializers, not `..Default::default()`: a custom core `Default` has a
/// delegating `Default` impl, so spreading it inside `From` would recurse forever.
#[test]
fn from_core_initializes_the_cache_without_spreading_default() {
    let content = generated_lib();

    for expected in [
        "__alef_items_view: ::core::default::Default::default(),",
        "__alef_child_view: ::core::default::Default::default(),",
        "items: val.items.into_iter().map(Into::into).collect(),",
    ] {
        assert!(content.contains(expected), "missing `{expected}`;\n{content}");
    }
    let start = content
        .find("impl From<my_lib::Parent> for Parent {")
        .expect("Parent core-to-binding impl");
    let end = content[start..]
        .find("\n}\n")
        .map(|offset| start + offset)
        .expect("Parent impl terminator");
    assert!(
        !content[start..end].contains("..Default::default()"),
        "spreading the type's own Default would recurse through the delegating impl;\n{}",
        &content[start..end]
    );
}

/// A setter (and the wither path) replaces the stored value, so it must drop the stale view.
#[test]
fn class_backed_setters_drop_the_cached_view() {
    let content = generated_lib();

    assert!(
        content.contains(
            "self.child = value.map(|value| value.clone().into()); \
             self.__alef_child_view = ::core::default::Default::default();"
        ),
        "the optional class setter must drop its cache;\n{content}"
    );
}

/// The PHPStan stub is the only place a PHP consumer can read the view contract: a class-backed
/// getter returns the same instance on every read, and mutating it updates the view (not the
/// parent's stored value) until the field is assigned back. A scalar-only type gets no note.
#[test]
fn class_backed_stubs_document_the_shared_instance_contract() {
    let api = ApiSurface {
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![child(), parent()],
        ..Default::default()
    };
    let stubs = PhpBackend.generate_type_stubs(&api, &make_config()).unwrap();
    let stub = stubs.iter().map(|file| file.content.as_str()).collect::<String>();
    assert!(
        stub.contains("Object-typed fields return the same PHP instance on every read."),
        "the stub must state the shared-view contract:\n{stub}"
    );

    let scalar_api = ApiSurface {
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Scalars".to_string(),
            rust_path: "my_lib::Scalars".to_string(),
            fields: vec![make_field("label", TypeRef::String, false)],
            is_clone: true,
            has_default: true,
            has_serde: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let scalar_stubs = PhpBackend.generate_type_stubs(&scalar_api, &make_config()).unwrap();
    let scalar_stub = scalar_stubs
        .iter()
        .map(|file| file.content.as_str())
        .collect::<String>();
    assert!(
        !scalar_stub.contains("Object-typed fields return the same PHP instance on every read."),
        "a scalar-only type must not get the shared-view note:\n{scalar_stub}"
    );
}

/// alef#1044: the cache initializers are copied into every constructor. They used to be collected
/// by iterating a hash map, so two runs over the same tree emitted them in different orders and
/// `alef verify` reported drift on a file generated moments earlier.
#[test]
fn cache_initializers_follow_declaration_order_across_runs() {
    let first = generated_lib();
    let second = generated_lib();
    assert_eq!(first, second, "identical input must generate identical bytes");

    let items = first
        .find("__alef_items_view: ::core::default::Default::default()")
        .expect("items cache initializer");
    let child = first
        .find("__alef_child_view: ::core::default::Default::default()")
        .expect("child cache initializer");
    assert!(
        items < child,
        "cache initializers must follow the field declaration order:\n{first}"
    );
}

/// The optional view getter must borrow with `?`, not an `is_none` guard: the generated crate is
/// compiled with `-D warnings` in consumers, and the guard trips `clippy::question_mark`.
#[test]
fn optional_view_getter_uses_the_question_mark_guard() {
    let content = generated_lib();
    assert!(
        content.contains("self.child.as_ref()?;"),
        "the optional getter must borrow through `?`:\n{content}"
    );
    assert!(
        !content.contains("if self.child.is_none()"),
        "the `is_none` guard trips clippy::question_mark:\n{content}"
    );
}
