//! The surface shared by the Java, C# and Zig wire-shape runtime tests: a data enum, a tagged unit
//! enum, a renamed unit enum, a `rename_all` struct and a function echoing each.

use alef::core::ir::PrimitiveType;
use alef::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};

pub fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    }
}

fn unit(name: &str) -> EnumVariant {
    EnumVariant {
        name: name.into(),
        ..Default::default()
    }
}

fn newtype(name: &str, ty: TypeRef) -> EnumVariant {
    EnumVariant {
        name: name.into(),
        fields: vec![field("_0", ty)],
        is_tuple: true,
        ..Default::default()
    }
}

fn enumeration(name: &str, rename_all: &str, variants: Vec<EnumVariant>) -> EnumDef {
    EnumDef {
        name: name.into(),
        rust_path: format!("wire_lib::{name}"),
        serde_rename_all: Some(rename_all.into()),
        has_serde: true,
        variants,
        ..Default::default()
    }
}

pub fn record(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("wire_lib::{name}"),
        fields,
        has_serde: true,
        is_clone: true,
        ..Default::default()
    }
}

pub fn echo(name: &str, ty: &str) -> FunctionDef {
    FunctionDef {
        name: name.into(),
        rust_path: format!("wire_lib::{name}"),
        params: vec![ParamDef {
            name: "value".into(),
            ty: TypeRef::Named(ty.into()),
            ..Default::default()
        }],
        return_type: TypeRef::Named(ty.into()),
        ..Default::default()
    }
}

pub fn api() -> ApiSurface {
    let tagged = EnumDef {
        serde_tag: Some("kind".into()),
        ..enumeration("Tagged", "snake_case", vec![unit("Dot"), unit("Dash")])
    };
    ApiSurface {
        crate_name: "wire_lib".into(),
        version: "0.1.0".into(),
        enums: vec![
            enumeration(
                "Measure",
                "snake_case",
                vec![
                    newtype("Number", TypeRef::Primitive(PrimitiveType::U32)),
                    newtype("Text", TypeRef::String),
                ],
            ),
            tagged,
            // Variants named after payload types: inside the sealed type the variant shadows them. ~keep
            enumeration(
                "Shape",
                "snake_case",
                vec![
                    unit("Empty"),
                    newtype("Camel", TypeRef::Named("Camel".into())),
                    newtype("Wrapped", TypeRef::Named("Camel".into())),
                    EnumVariant {
                        name: "Sized".into(),
                        fields: vec![field("max_depth", TypeRef::Primitive(PrimitiveType::U32))],
                        ..Default::default()
                    },
                ],
            ),
            enumeration("Kebab", "kebab-case", vec![unit("DarkBlue"), unit("PaleRed")]),
        ],
        types: vec![
            TypeDef {
                serde_rename_all: Some("camelCase".into()),
                ..record(
                    "Camel",
                    vec![field("max_depth", TypeRef::Primitive(PrimitiveType::U32))],
                )
            },
            record(
                "Holder",
                vec![
                    field("measure", TypeRef::Named("Measure".into())),
                    field("tagged", TypeRef::Named("Tagged".into())),
                    field("kebab", TypeRef::Named("Kebab".into())),
                ],
            ),
        ],
        functions: vec![
            echo("echo_camel", "Camel"),
            echo("echo_measure", "Measure"),
            echo("echo_tagged", "Tagged"),
            echo("echo_kebab", "Kebab"),
            echo("echo_holder", "Holder"),
            echo("echo_shape", "Shape"),
        ],
        ..Default::default()
    }
}
