//! Every keyword `api.py` passes to a native constructor is one its `#[new]` declares (#1583). ~keep

use std::collections::BTreeSet;

use crate::core::backend::Backend;
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};

fn named(name: &str) -> TypeRef {
    TypeRef::Named(name.to_string())
}

fn renamed(name: &str, wire: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        serde_rename: Some(wire.to_string()),
        ..Default::default()
    }
}

fn dto(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("covlib::{name}"),
        has_serde: true,
        has_default: true,
        fields,
        ..Default::default()
    }
}

fn surface() -> ApiSurface {
    let list = |ty: TypeRef| TypeRef::Vec(Box::new(ty));
    let optional = |name: &str, wire: &str, ty: TypeRef| FieldDef {
        optional: true,
        ..renamed(name, wire, ty)
    };
    let request = dto(
        "Request",
        vec![
            renamed("cache_type", "type", named("Kind")),
            optional("call_type", "call", named("Kind")),
            renamed("choice", "choice_kind", named("Choice")),
            optional("extra_choice", "extra", named("Choice")),
            renamed("kinds", "kind_list", list(named("Kind"))),
            renamed("choices", "choice_list", list(named("Choice"))),
            renamed("inner", "inner_cfg", named("Inner")),
            renamed("inners", "inner_list", list(named("Inner"))),
            renamed("inner_grid", "grid", list(list(named("Inner")))),
            renamed("label", "title", TypeRef::String),
        ],
    );
    ApiSurface {
        crate_name: "covlib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![request, dto("Inner", vec![renamed("depth", "level", TypeRef::String)])],
        enums: vec![
            EnumDef {
                name: "Kind".to_string(),
                rust_path: "covlib::Kind".to_string(),
                variants: vec![EnumVariant {
                    name: "Ephemeral".to_string(),
                    ..Default::default()
                }],
                has_serde: true,
                ..Default::default()
            },
            EnumDef {
                name: "Choice".to_string(),
                rust_path: "covlib::Choice".to_string(),
                variants: vec![EnumVariant {
                    name: "Named".to_string(),
                    fields: vec![FieldDef {
                        name: "name".to_string(),
                        ty: TypeRef::String,
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                has_serde: true,
                ..Default::default()
            },
        ],
        functions: vec![FunctionDef {
            name: "send".to_string(),
            rust_path: "covlib::send".to_string(),
            params: vec![ParamDef {
                name: "request".to_string(),
                ty: named("Request"),
                ..Default::default()
            }],
            return_type: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    }
}

/// The native binding source and the `api.py` facade.
fn render(api: &ApiSurface, extra_config: &str) -> (String, String) {
    let cfg: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "covlib"
sources = ["src/lib.rs"]
{extra_config}
"#
    ))
    .expect("fixture alef.toml parses");
    let config = cfg.resolve().expect("fixture alef.toml resolves").remove(0);
    let backend = crate::backends::pyo3::Pyo3Backend;
    let content = |files: Vec<crate::core::backend::GeneratedFile>, name: &str| {
        files
            .into_iter()
            .find(|file| file.path.ends_with(name))
            .unwrap_or_else(|| panic!("{name} is generated"))
            .content
    };
    let binding = backend
        .generate_bindings(api, &config)
        .expect("binding generation succeeds");
    let public = backend
        .generate_public_api(api, &config)
        .expect("api generation succeeds");
    (content(binding, "lib.rs"), content(public, "api.py"))
}

/// The keyword names of the `#[new]` of `type_name`, as Python sees them.
fn constructor_keywords(binding: &str, type_name: &str) -> BTreeSet<String> {
    let block = binding
        .split(&format!("impl {type_name} {{"))
        .nth(1)
        .unwrap_or_else(|| panic!("impl {type_name} in:\n{binding}"));
    let signature = block
        .split("#[pyo3(signature = (")
        .nth(1)
        .and_then(|rest| rest.split("))]").next())
        .unwrap_or_else(|| panic!("#[new] signature of {type_name} in:\n{block}"));
    signature
        .split(", ")
        .map(|part| {
            part.split('=')
                .next()
                .unwrap_or(part)
                .trim_start_matches("r#")
                .to_string()
        })
        .filter(|name| name != "*")
        .collect()
}

/// The keyword names of the `_rust.{type_name}(` call spread over lines in `api.py`.
fn passed_keywords(facade: &str, type_name: &str) -> BTreeSet<String> {
    let call = facade
        .split(&format!("_rust.{type_name}(\n"))
        .nth(1)
        .and_then(|rest| rest.split("\n    )\n").next())
        .unwrap_or_else(|| panic!("_rust.{type_name}( in:\n{facade}"));
    call.lines()
        .filter_map(|line| line.strip_prefix("        "))
        .filter(|line| !line.starts_with("**"))
        .map(|line| line.split('=').next().unwrap_or(line).to_string())
        .collect()
}

#[test]
fn converters_pass_the_constructor_keyword_for_every_field_shape() {
    let (binding, facade) = render(&surface(), "");

    for type_name in ["Request", "Inner"] {
        assert_eq!(
            passed_keywords(&facade, type_name),
            constructor_keywords(&binding, type_name),
            "{facade}"
        );
    }
    assert!(passed_keywords(&facade, "Request").contains("type"), "{facade}");
}

#[test]
fn the_visitor_override_is_passed_under_the_bridge_parameter_name() {
    let mut api = surface();
    api.types[1].fields.push(FieldDef {
        name: "handler".to_string(),
        ty: named("VisitorHandle"),
        optional: true,
        ..Default::default()
    });
    let (binding, facade) = render(
        &api,
        r#"
[[crates.trait_bridges]]
trait_name = "Visitor"
type_alias = "VisitorHandle"
param_name = "visitor"
bind_via = "options_field"
options_type = "Inner"
options_field = "handler"
"#,
    );

    assert!(
        passed_keywords(&facade, "Inner").contains("visitor"),
        "{binding}\n{facade}"
    );
    assert!(!passed_keywords(&facade, "Inner").contains("handler"), "{facade}");
}

#[test]
fn a_streaming_request_built_from_its_first_field_uses_the_constructor_keyword() {
    let mut api = surface();
    api.types.push(dto(
        "WatchRequest",
        vec![renamed("topic_name", "type", TypeRef::String)],
    ));
    let (_, facade) = render(
        &api,
        r#"
[[crates.adapters]]
name = "watch"
pattern = "streaming"
owner_type = "Engine"
core_path = "watch"
item_type = "Request"
request_type = "covlib::WatchRequest"
params = [{ name = "req", type = "WatchRequest" }]
"#,
    );

    assert!(facade.contains("_rust.WatchRequest(type=topic_name)"), "{facade}");
}
