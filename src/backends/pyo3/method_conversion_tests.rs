//! Wrappers for methods of classes whose public name is the native class.

use crate::core::backend::Backend;
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, FieldDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

fn config(adapters: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "_test_lib"

[crates.python.stubs]
output = "packages/python/test_lib"
{adapters}
"#
    ))
    .expect("fixture alef.toml parses");
    cfg.resolve().expect("fixture alef.toml resolves").remove(0)
}

const STREAMING: &str = r#"
[[crates.adapters]]
name = "watch"
pattern = "streaming"
owner_type = "Engine"
core_path = "watch"
item_type = "Report"
error_type = "anyhow::Error"
params = [{ name = "config", type = "Config" }]
"#;

const ASYNC_METHOD: &str = r#"
[[crates.adapters]]
name = "fetch"
pattern = "async_method"
owner_type = "Engine"
core_path = "fetch"
returns = "Report"
params = [{ name = "config", type = "Config" }]
"#;

fn data(name: &str) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        has_default: true,
        has_serde: true,
        is_clone: true,
        fields: vec![FieldDef {
            name: "label".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn method(name: &str, takes_config: bool, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params: takes_config
            .then(|| ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("Config".to_string()),
                ..Default::default()
            })
            .into_iter()
            .collect(),
        return_type,
        receiver: Some(ReceiverKind::Ref),
        ..Default::default()
    }
}

fn surface(methods: Vec<MethodDef>) -> ApiSurface {
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            data("Config"),
            data("Report"),
            TypeDef {
                name: "Engine".to_string(),
                rust_path: "test_lib::Engine".to_string(),
                is_opaque: true,
                methods,
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

struct Rendered {
    api_py: String,
    init_py: String,
    stub: String,
}

fn render(api: &ApiSurface, config: &ResolvedCrateConfig) -> Rendered {
    let backend = crate::backends::pyo3::Pyo3Backend;
    let public = backend.generate_public_api(api, config).expect("public API");
    let find = |suffix: &str| {
        public
            .iter()
            .find(|file| file.path.ends_with(suffix))
            .unwrap_or_else(|| panic!("{suffix} is generated"))
            .content
            .clone()
    };
    let stubs = backend.generate_type_stubs(api, config).expect("stubs");
    Rendered {
        api_py: find("api.py"),
        init_py: find("__init__.py"),
        stub: stubs[0].content.clone(),
    }
}

#[test]
fn a_class_without_published_types_in_its_methods_gets_no_wrapper() {
    let rendered = render(&surface(vec![method("name", false, TypeRef::String)]), &config(""));
    assert!(!rendered.api_py.contains("setattr("), "{}", rendered.api_py);
    assert!(!rendered.api_py.contains("functools"), "{}", rendered.api_py);
    assert!(!rendered.init_py.contains("_api"), "{}", rendered.init_py);
    assert!(!rendered.stub.contains("options."), "{}", rendered.stub);
}

#[test]
fn a_package_without_functions_still_imports_the_wrappers() {
    let api = surface(vec![method("report", true, TypeRef::Named("Report".to_string()))]);
    let rendered = render(&api, &config(""));
    assert!(
        rendered.init_py.contains("from . import api as _api  # noqa: F401\n"),
        "{}",
        rendered.init_py
    );
    assert!(
        rendered.api_py.contains("    return _from_native_report(result)\n"),
        "{}",
        rendered.api_py
    );
    assert!(
        rendered
            .stub
            .contains("def report(self, config: options.Config | Config) -> options.Report: ..."),
        "{}",
        rendered.stub
    );
}

#[test]
fn a_static_method_is_installed_as_a_static_method() {
    let mut constructor = method("tuned", true, TypeRef::Named("Engine".to_string()));
    constructor.is_static = true;
    constructor.receiver = None;
    let rendered = render(&surface(vec![constructor]), &config(""));
    assert!(
        rendered
            .api_py
            .contains("def _alef_engine__tuned(config: Any) -> Any:\n"),
        "{}",
        rendered.api_py
    );
    assert!(
        rendered.api_py.contains("    staticmethod(_alef_engine__tuned),\n"),
        "{}",
        rendered.api_py
    );
}

#[test]
fn a_streaming_method_converts_items_once() {
    let api = surface(vec![method("watch", true, TypeRef::String)]);
    let rendered = render(&api, &config(STREAMING));
    assert!(
        rendered.api_py.contains(
            "    return _alef_convert_stream(_alef_native_engine__watch(self, _rust_config), _from_native_report)\n"
        ),
        "{}",
        rendered.api_py
    );
    assert!(rendered.api_py.contains("        yield item\n"), "{}", rendered.api_py);
    assert!(
        !rendered.api_py.contains("yield _from_native_report(item)"),
        "the adapter function must not convert a second time:\n{}",
        rendered.api_py
    );
    assert!(
        rendered.stub.contains("-> AsyncIterator[options.Report]: ..."),
        "{}",
        rendered.stub
    );
}

#[test]
fn an_async_adapter_method_converts_its_result_once() {
    let api = surface(vec![method("fetch", true, TypeRef::Named("Report".to_string()))]);
    let rendered = render(&api, &config(ASYNC_METHOD));
    assert!(
        rendered
            .api_py
            .contains("async def _alef_engine__fetch(self: Any, config: Any) -> Any:\n"),
        "{}",
        rendered.api_py
    );
    assert!(
        rendered
            .api_py
            .contains("    result = await _alef_native_engine__fetch(self, _rust_config)\n"),
        "{}",
        rendered.api_py
    );
    assert!(
        rendered.api_py.contains("    return await engine.fetch("),
        "the adapter function must not convert a second time:\n{}",
        rendered.api_py
    );
}

#[test]
fn a_method_hidden_by_a_field_getter_is_not_replaced() {
    let mut api = surface(Vec::new());
    let mut holder = data("Holder");
    holder.has_default = false;
    holder.is_return_type = true;
    holder.methods = vec![method("label", true, TypeRef::String)];
    api.types.push(holder);
    let rendered = render(&api, &config(""));
    assert!(!rendered.api_py.contains("setattr("), "{}", rendered.api_py);
}

#[test]
fn methods_whose_joined_names_coincide_get_their_own_wrappers() {
    let report = || TypeRef::Named("Report".to_string());
    let mut api = surface(Vec::new());
    for (owner, name) in [("Reader", "text_parse"), ("ReaderText", "parse")] {
        api.types.push(TypeDef {
            name: owner.to_string(),
            rust_path: format!("test_lib::{owner}"),
            is_opaque: true,
            methods: vec![method(name, true, report())],
            ..Default::default()
        });
    }
    let rendered = render(&api, &config(""));
    for wrapper in ["def _alef_reader__text_parse(", "def _alef_reader_text__parse("] {
        assert_eq!(rendered.api_py.matches(wrapper).count(), 1, "{}", rendered.api_py);
    }
}
