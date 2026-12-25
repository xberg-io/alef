use super::emit_mirror_error;
use super::tests::duration_error;
use crate::core::ir::TypeRef;

/// Every integer the bridge widens must be converted, whatever holds it. The emitted methods are
/// compiled against a core type returning the Rust shapes.
#[test]
fn error_methods_returning_widened_numbers_compile() {
    use crate::core::ir::{ErrorVariant, PrimitiveType};

    let number = |primitive| Box::new(TypeRef::Primitive(primitive));
    let text = || Box::new(TypeRef::String);
    let shapes = [
        ("scalar", *number(PrimitiveType::U32), false, "u32"),
        (
            "limit",
            TypeRef::Optional(number(PrimitiveType::Usize)),
            false,
            "Option<usize>",
        ),
        ("sizes", TypeRef::Vec(number(PrimitiveType::U32)), false, "Vec<u32>"),
        (
            "counts",
            TypeRef::Map(text(), number(PrimitiveType::U32)),
            false,
            "HashMap<String, u32>",
        ),
        (
            "rows",
            TypeRef::Optional(Box::new(TypeRef::Vec(number(PrimitiveType::U16)))),
            false,
            "Option<Vec<u16>>",
        ),
        (
            "seen",
            TypeRef::Optional(number(PrimitiveType::U32)),
            true,
            "Option<&u32>",
        ),
        ("slice", TypeRef::Vec(number(PrimitiveType::I32)), true, "&[i32]"),
        (
            "table",
            TypeRef::Map(text(), number(PrimitiveType::U8)),
            true,
            "&HashMap<String, u8>",
        ),
        (
            "waits",
            TypeRef::Vec(Box::new(TypeRef::Duration)),
            false,
            "Vec<std::time::Duration>",
        ),
    ];
    let mut error = duration_error(TypeRef::Duration);
    let template = error.methods.remove(0);
    let mut core_methods = String::new();
    for (name, return_type, returns_ref, rust) in shapes {
        let mut method = template.clone();
        method.name = name.to_string();
        method.return_type = return_type;
        method.returns_ref = returns_ref;
        error.methods.push(method);
        core_methods.push_str(&format!("pub fn {name}(&self) -> {rust} {{ todo!() }}\n"));
    }
    error.variants.push(ErrorVariant {
        name: "Boom".into(),
        is_unit: true,
        ..Default::default()
    });
    let mut mirror = String::new();
    emit_mirror_error(&mut mirror, &error, "demo");
    let mirror: String = mirror
        .lines()
        .filter(|line| !line.trim_start().starts_with("#[frb"))
        .map(|line| format!("{line}\n"))
        .collect();
    let source = format!(
        "pub mod demo {{\nuse std::collections::HashMap;\npub enum ApiError {{ Boom }}\n\
         impl ApiError {{\n{core_methods}}}\n}}\n{mirror}"
    );

    let directory = tempfile::tempdir().expect("tempdir");
    std::fs::write(directory.path().join("mirror.rs"), &source).expect("write source");
    let output = std::process::Command::new("rustc")
        .args([
            "--edition",
            "2024",
            "--crate-type",
            "lib",
            "--emit",
            "metadata",
            "mirror.rs",
        ])
        .current_dir(directory.path())
        .output()
        .expect("run rustc");
    assert!(
        output.status.success(),
        "{}\n{source}",
        String::from_utf8_lossy(&output.stderr)
    );
}
