//! `#[non_exhaustive]` core enums in extendr's bespoke enum conversion.
//!
//! `enum_conversions::catch_all` used
//! `EnumDef::admits_variants_beyond_generated_arms()` for BOTH directions, so a
//! `#[non_exhaustive]` core enum (a downstream crate's `WarningKind`) emitted
//! `_ => Self::default()` in the binding->core `From` impl. There `Self` is the CORE type, which
//! is `E0599: no function or associated item named 'default'` whenever the core enum implements
//! no `Default` -- the failure reproduced by the compile probes below. The reported core->binding
//! match also lacked its wildcard (`E0004`); on this pinned release that direction does emit one,
//! but undocumented, so the tests also pin the requirement and its generated comment there.
//!
//! The attribute describes the CORE type, not the binding enum: extendr declares the binding enum
//! from exactly the extracted variants, so binding->core is exhaustive and needs no wildcard;
//! core->binding keeps a wildcard, documented in the generated code, that maps an unknown core
//! variant to the binding enum's `Default` rather than silently pretending it exists.

use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};
use std::collections::HashMap;

fn unit_variant(name: &str) -> EnumVariant {
    EnumVariant {
        name: name.to_string(),
        ..Default::default()
    }
}

fn gated_unit_variant(name: &str, cfg: &str) -> EnumVariant {
    EnumVariant {
        name: name.to_string(),
        cfg: Some(cfg.to_string()),
        ..Default::default()
    }
}

fn payload_variant(name: &str) -> EnumVariant {
    EnumVariant {
        name: name.to_string(),
        is_tuple: true,
        fields: vec![FieldDef {
            name: "_0".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn warning_kind(is_non_exhaustive: bool, has_default: bool) -> EnumDef {
    EnumDef {
        name: "WarningKind".to_string(),
        rust_path: "test_lib::WarningKind".to_string(),
        variants: vec![unit_variant("ImageExtractionFailed"), unit_variant("UnsupportedFormat")],
        is_non_exhaustive,
        has_default,
        ..Default::default()
    }
}

fn generate_binding_to_core(enum_def: &EnumDef) -> String {
    super::super::enum_conversions::gen_from_binding_to_core(enum_def, "test_lib", &HashMap::new(), Some(&[]))
}

fn generate_core_to_binding(enum_def: &EnumDef) -> String {
    super::super::enum_conversions::gen_from_core_to_binding(enum_def, "test_lib", &HashMap::new(), Some(&[]))
}

/// The reported shape: a `#[non_exhaustive]` core enum without `Default`. The binding enum is
/// declared from exactly the extracted variants, so binding->core must be a plain exhaustive
/// match -- no `_ => Self::default()` calling a `Default` the core enum does not implement.
#[test]
fn binding_to_core_non_exhaustive_without_default_stays_exhaustive() {
    let out = generate_binding_to_core(&warning_kind(true, false));

    assert!(
        out.contains("impl From<WarningKind> for test_lib::WarningKind"),
        "fixture no longer exercises the binding->core conversion:\n{out}"
    );
    assert!(
        out.contains("WarningKind::ImageExtractionFailed => Self::ImageExtractionFailed,")
            && out.contains("WarningKind::UnsupportedFormat => Self::UnsupportedFormat,"),
        "every extracted variant must keep its binding->core arm:\n{out}"
    );
    assert!(
        !out.contains("_ =>"),
        "the binding enum mirrors the extracted variants, so `#[non_exhaustive]` on the core type \
         must not add a binding->core wildcard:\n{out}"
    );
    assert!(
        !out.contains("Self::default()"),
        "binding->core must never call `Default` on a core enum that has none (E0599):\n{out}"
    );
}

/// Same enum, but the core type does implement `Default`. The binding-side match is still
/// exhaustive, so the attribute alone must not add a wildcard here either -- the fix is not
/// "call `Default` only when it exists", it is "this direction never needs the arm".
#[test]
fn binding_to_core_non_exhaustive_with_default_stays_exhaustive() {
    let out = generate_binding_to_core(&warning_kind(true, true));

    assert!(
        !out.contains("_ =>"),
        "a `#[non_exhaustive]` core enum must not add a binding->core wildcard even when the core \
         type implements `Default`:\n{out}"
    );
    assert!(
        !out.contains("Self::default()"),
        "an exhaustive binding-side match must not carry a redundant fallback:\n{out}"
    );
}

/// The core->binding direction DOES need a wildcard for `#[non_exhaustive]`, and the generated
/// comment must say what the fallback is so an unknown core variant is never silently mapped onto
/// an unrelated known one.
#[test]
fn core_to_binding_non_exhaustive_emits_documented_fallback() {
    for has_default in [false, true] {
        let out = generate_core_to_binding(&warning_kind(true, has_default));

        assert!(
            out.contains("impl From<test_lib::WarningKind> for WarningKind"),
            "fixture no longer exercises the core->binding conversion:\n{out}"
        );
        assert!(
            out.contains("_ => Self::default(),"),
            "a `#[non_exhaustive]` core enum needs a core->binding wildcard (has_default={has_default}):\n{out}"
        );
        assert!(
            out.contains("#[non_exhaustive]") && out.contains("binding enum's documented `Default` variant"),
            "the core->binding wildcard must document its fallback (has_default={has_default}):\n{out}"
        );
    }
}

/// Negative control: an exhaustive core enum keeps the pre-existing behavior -- no wildcard in
/// either direction. Without this, a "fix" that always emits the new documented arm would pass the
/// tests above while changing every generated R enum.
#[test]
fn exhaustive_enum_emits_no_wildcard_in_either_direction() {
    let enum_def = warning_kind(false, false);

    let binding_to_core = generate_binding_to_core(&enum_def);
    let core_to_binding = generate_core_to_binding(&enum_def);

    assert!(
        !binding_to_core.contains("_ =>") && !core_to_binding.contains("_ =>"),
        "an exhaustive core enum must stay wildcard-free:\nbinding->core:\n{binding_to_core}\n\
         core->binding:\n{core_to_binding}"
    );
}

/// A wildcard that IS required (here extendr's data-variant condition, which also fires for a
/// `#[non_exhaustive]` enum with payloads) must still not call a missing `Default`. The fallback
/// is the first ungated unit variant -- one that exists in every build -- and the generated
/// comment names it.
#[test]
fn binding_to_core_required_fallback_without_core_default_uses_a_real_variant() {
    let mut enum_def = warning_kind(true, false);
    enum_def.variants.push(payload_variant("Payload"));

    let out = generate_binding_to_core(&enum_def);

    assert!(
        out.contains("_ => Self::ImageExtractionFailed,"),
        "the documented fallback must be a core variant that exists:\n{out}"
    );
    assert!(
        out.contains("implements no `Default`") && out.contains("documented fallback"),
        "the fallback must be documented in the generated code:\n{out}"
    );
    assert!(
        !out.contains("Self::default()"),
        "a missing core `Default` must never be called (E0599):\n{out}"
    );
}

/// A core type that does implement `Default` keeps using it as the fallback -- the pre-existing
/// behavior for the cases that genuinely need an arm.
#[test]
fn binding_to_core_required_fallback_with_core_default_uses_default() {
    let mut enum_def = warning_kind(true, true);
    enum_def.variants.push(payload_variant("Payload"));

    let out = generate_binding_to_core(&enum_def);

    assert!(
        out.contains("_ => Self::default(),"),
        "a core enum that implements `Default` keeps it as the documented fallback:\n{out}"
    );
}

/// The fallback must skip a cfg-gated unit variant: it does not exist in every feature subset, so
/// `_ => Self::Gated` fails to compile when the gate is off. The first UNGATED unit variant is the
/// only value safe to name in a wildcard.
#[test]
fn binding_to_core_fallback_skips_cfg_gated_unit_variants() {
    let enum_def = EnumDef {
        name: "Status".to_string(),
        rust_path: "test_lib::Status".to_string(),
        variants: vec![
            gated_unit_variant("Experimental", r#"feature = "experimental""#),
            unit_variant("Stable"),
            payload_variant("Payload"),
        ],
        ..Default::default()
    };

    let out = generate_binding_to_core(&enum_def);

    assert!(
        out.contains("_ => Self::Stable,"),
        "the fallback must be the ungated unit variant:\n{out}"
    );
    assert!(
        !out.contains("_ => Self::Experimental,"),
        "a cfg-gated unit variant must never be the wildcard fallback:\n{out}"
    );
    assert!(
        out.contains("#[cfg(feature = \"experimental\")]\n            Status::Experimental => Self::Experimental,"),
        "the gated variant keeps its own arm under its gate:\n{out}"
    );
    assert!(
        out.contains("an ungated unit variant"),
        "the note must explain why the chosen fallback exists in every build:\n{out}"
    );
}

/// When every unit variant is cfg-gated there is no value that exists in every build, so naming
/// one would trade E0599 for a match arm that disappears with its feature. The documented panic is
/// the honest arm; a core enum that implements `Default` still uses it instead.
#[test]
fn binding_to_core_fallback_panics_when_every_unit_variant_is_gated() {
    let mut enum_def = EnumDef {
        name: "Status".to_string(),
        rust_path: "test_lib::Status".to_string(),
        variants: vec![
            gated_unit_variant("Experimental", r#"feature = "experimental""#),
            gated_unit_variant("Beta", r#"feature = "beta""#),
            payload_variant("Payload"),
        ],
        ..Default::default()
    };

    let out = generate_binding_to_core(&enum_def);

    assert!(
        out.contains("unreachable!(\"`Status` has no ungated unit variant to fall back to\")"),
        "every-gated unit variants must fall through to the documented panic:\n{out}"
    );
    assert!(
        out.contains("has no ungated unit variant") && out.contains("no feature subset"),
        "the panic arm must be documented:\n{out}"
    );
    assert!(
        !out.contains("_ => Self::Experimental,") && !out.contains("_ => Self::Beta,"),
        "no cfg-gated unit variant may be named in the wildcard:\n{out}"
    );

    enum_def.has_default = true;
    let out = generate_binding_to_core(&enum_def);

    assert!(
        out.contains("_ => Self::default(),"),
        "a core enum with `Default` keeps it instead of panicking:\n{out}"
    );
    assert!(
        !out.contains("unreachable!("),
        "the `Default` fallback replaces the panic when one exists:\n{out}"
    );
}

/// The same defect in the flat-data-enum shape, whose binding->core `From` matches an open
/// discriminator string and therefore always ends in a wildcard.
#[test]
fn flat_binding_to_core_without_core_default_uses_a_real_variant() {
    let enum_def = EnumDef {
        name: "Event".to_string(),
        rust_path: "test_lib::Event".to_string(),
        variants: vec![
            unit_variant("Ready"),
            EnumVariant {
                name: "Message".to_string(),
                is_tuple: true,
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let out = super::super::bridges::gen_extendr_flat_data_enum_to_core(&enum_def, "test_lib");

    assert!(
        out.contains("_ => Self::Ready,"),
        "an unrecognized discriminator must map to a core variant that exists:\n{out}"
    );
    assert!(
        out.contains("unrecognized discriminator") && out.contains("implements no `Default`"),
        "the flat enum's fallback must be documented in the generated code:\n{out}"
    );
    assert!(
        !out.contains("Self::default()"),
        "a missing core `Default` must never be called (E0599):\n{out}"
    );
}

const BINDING_ENUM_WITH_DEFAULT: &str = r#"
#[derive(Debug, Clone, Copy, Default)]
pub enum WarningKind {
    #[default]
    ImageExtractionFailed,
    UnsupportedFormat,
}
"#;

/// Compile the generated conversions across a real crate boundary, the only place `rustc` enforces
/// `#[non_exhaustive]`. A single-file probe cannot reproduce `E0004`: the attribute only affects
/// downstream crates, so the core enum lives in its own rlib and the generated impls live in the
/// dependent crate, exactly like the failure a downstream crate reported.
fn compile_generated_conversions(core_source: &str, generated: &str) -> Result<(), String> {
    let dir = tempfile::tempdir().expect("temporary rustc probe");
    let core_rs = dir.path().join("test_lib.rs");
    std::fs::write(&core_rs, core_source).expect("write core fixture");
    let core_rlib = dir.path().join("libtest_lib.rlib");
    let core = std::process::Command::new("rustc")
        .args(["--edition=2024", "--crate-name", "test_lib", "--crate-type", "lib"])
        .arg(&core_rs)
        .arg("-o")
        .arg(&core_rlib)
        .output()
        .expect("run rustc on the core fixture");
    if !core.status.success() {
        return Err(format!(
            "core fixture failed to compile:\n{}",
            String::from_utf8_lossy(&core.stderr)
        ));
    }

    let probe_rs = dir.path().join("probe.rs");
    std::fs::write(
        &probe_rs,
        format!("{BINDING_ENUM_WITH_DEFAULT}\n{generated}\nfn main() {{}}\n"),
    )
    .expect("write conversion probe");
    let probe = dir.path().join("probe");
    let output = std::process::Command::new("rustc")
        .args(["--edition=2024", "--crate-name", "probe"])
        .arg(&probe_rs)
        .arg("--extern")
        .arg(format!("test_lib={}", core_rlib.display()))
        .arg("-o")
        .arg(&probe)
        .output()
        .expect("run rustc on the generated conversions");
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

fn both_directions(enum_def: &EnumDef) -> String {
    format!(
        "{}\n{}",
        generate_binding_to_core(enum_def),
        generate_core_to_binding(enum_def)
    )
}

#[test]
fn generated_non_exhaustive_conversion_compiles_without_core_default() {
    let core_source = r#"
#[non_exhaustive]
#[derive(Debug, Clone, Copy)]
pub enum WarningKind {
    ImageExtractionFailed,
    UnsupportedFormat,
}
"#;
    compile_generated_conversions(core_source, &both_directions(&warning_kind(true, false)))
        .expect("generated conversions for a non_exhaustive core enum without Default must compile");
}

#[test]
fn generated_non_exhaustive_conversion_compiles_with_core_default() {
    let core_source = r#"
#[non_exhaustive]
#[derive(Debug, Clone, Copy, Default)]
pub enum WarningKind {
    #[default]
    ImageExtractionFailed,
    UnsupportedFormat,
}
"#;
    compile_generated_conversions(core_source, &both_directions(&warning_kind(true, true)))
        .expect("generated conversions for a non_exhaustive core enum with Default must compile");
}
