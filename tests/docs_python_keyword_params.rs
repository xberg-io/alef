use alef::core::config::{Language, NewAlefConfig};
use alef::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

fn params() -> Vec<ParamDef> {
    vec![
        ParamDef {
            name: "from".into(),
            ty: TypeRef::String,
            ..Default::default()
        },
        ParamDef {
            name: "class".into(),
            ty: TypeRef::String,
            optional: true,
            ..Default::default()
        },
    ]
}

/// The Python reference names parameters as the stub does, or its signatures and examples do not
/// parse (#1384).
#[test]
fn python_reference_escapes_keyword_parameter_names() {
    let api = ApiSurface {
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        functions: vec![FunctionDef {
            name: "shift".into(),
            rust_path: "demo::shift".into(),
            params: params(),
            return_type: TypeRef::String,
            doc: "Shift.\n\n# Arguments\n\n* `from` - Where to start.".into(),
            ..Default::default()
        }],
        types: vec![TypeDef {
            name: "Calc".into(),
            rust_path: "demo::Calc".into(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "move_by".into(),
                receiver: Some(ReceiverKind::Ref),
                params: params(),
                return_type: TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let config: NewAlefConfig =
        toml::from_str("[workspace]\nlanguages = ['python']\n[[crates]]\nname = 'demo'\nsources = []\n").unwrap();
    let config = config.resolve().unwrap().remove(0);

    let files = alef::docs::generate_docs(&api, &config, &[Language::Python], "docs").unwrap();
    let page = &files
        .iter()
        .find(|file| file.path.ends_with("api-python.md"))
        .expect("Python reference page")
        .content;

    for expected in [
        "def shift(from_: str, class_: str = None) -> str",
        "def move_by(self, from_: str, class_: str) -> str",
        "class_=\"value\"",
        "| `from_` | `str` | Yes | Where to start. |",
        "| `class_` |",
    ] {
        assert!(page.contains(expected), "missing `{expected}` in:\n{page}");
    }
    for unspellable in ["from: str", "class: str", ", class=", "| `from` |", "| `class` |"] {
        assert!(!page.contains(unspellable), "`{unspellable}` in:\n{page}");
    }
}
