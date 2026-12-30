use super::*;
use crate::core::ir::MethodDef;

fn param(ty: TypeRef, original: &str, optional: bool) -> ParamDef {
    ParamDef {
        name: "value".to_string(),
        ty,
        optional,
        is_ref: true,
        original_type: Some(original.to_string()),
        ..ParamDef::default()
    }
}

fn single() -> TypeRef {
    TypeRef::Named("Input".to_string())
}

fn many() -> TypeRef {
    TypeRef::Vec(Box::new(single()))
}

#[test]
fn should_convert_the_plain_argument_into_each_wrapped_shape() {
    for (ty, original, optional, expected) in [
        (single(), "&Input", false, "&v_core"),
        (single(), "&Box<Input>", false, "&Box::new(Clone::clone(&v_core))"),
        (
            single(),
            "&std::sync::Arc<Input>",
            false,
            "&std::sync::Arc::new(Clone::clone(&v_core))",
        ),
        (
            single(),
            "Option<&Box<Input>>",
            true,
            "v_core.map(|v| Box::new(Clone::clone(v))).as_ref()",
        ),
        (single(), "&Option<Input>", true, "&v_core.cloned()"),
        (many(), "&Option<Vec<Input>>", true, "&v_core.map(|v| v.to_vec())"),
        (
            many(),
            "Option<&Vec<Input>>",
            true,
            "v_core.map(|v| v.to_vec()).as_ref()",
        ),
        (many(), "&[&Input]", false, "&v_core.iter().collect::<Vec<_>>()"),
        (
            many(),
            "&[Box<Input>]",
            false,
            "&v_core.iter().map(|v| Box::new(Clone::clone(v))).collect::<Vec<_>>()",
        ),
        (
            many(),
            "Option<&[&Input]>",
            true,
            "v_core.map(|v| v.iter().collect::<Vec<_>>()).as_deref()",
        ),
        (
            many(),
            "Option<&Vec<&Input>>",
            true,
            "v_core.map(|v| v.iter().collect::<Vec<_>>()).as_ref()",
        ),
    ] {
        let plain = if optional { "v_core" } else { "&v_core" };
        let param = param(ty, original, optional);
        assert_eq!(
            rewrap(&param, &AHashSet::new(), plain.to_string()),
            expected,
            "{original}"
        );
    }
}

#[test]
fn should_leave_an_opaque_argument_alone() {
    let opaque = AHashSet::from_iter(["Input".to_string()]);
    let param = param(single(), "&Box<Input>", false);
    assert_eq!(rewrap(&param, &opaque, "&value.inner".to_string()), "&value.inner");
}

#[test]
fn should_call_a_shape_unlendable_only_when_no_conversion_exists() {
    let input = |is_clone| {
        let mirrored = Mirrored {
            is_clone,
            is_enum: false,
            buildable: true,
        };
        AHashMap::from_iter([("Input", mirrored)])
    };
    let (cloneable, not_cloneable) = (input(true), input(false));
    for (ty, original, unlendable_without_clone, unlendable) in [
        (single(), "&Input", false, false),
        (single(), "&Box<Input>", true, false),
        (many(), "&[&Input]", false, false),
        (single(), "&'static Input", true, true),
        (single(), "&std::rc::Rc<Input>", true, true),
        (many(), "&[&Box<Input>]", true, true),
        (TypeRef::Vec(Box::new(TypeRef::Char)), "&'static [char]", true, true),
    ] {
        let param = param(ty, original, false);
        assert_eq!(is_unlendable(&param, &cloneable), unlendable, "{original}");
        assert_eq!(
            is_unlendable(&param, &not_cloneable),
            unlendable_without_clone,
            "{original}"
        );
    }
}

#[test]
fn should_omit_only_the_uncallable_items_of_a_covered_language() {
    let function = |name: &str, original: &str| crate::core::ir::FunctionDef {
        name: name.to_string(),
        params: vec![param(TypeRef::Vec(Box::new(TypeRef::Char)), original, false)],
        ..Default::default()
    };
    let api = ApiSurface {
        functions: vec![function("kept", "&[char]"), function("dropped", "&'static [char]")],
        ..ApiSurface::default()
    };
    let config = ResolvedCrateConfig::default();
    let omitted = omit_unlendable(&api, &config, Language::Python).expect("an item to omit");
    let names: Vec<&str> = omitted.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["kept"]);
    assert!(omit_unlendable(&api, &config, Language::Go).is_none());
}

#[test]
fn should_lend_a_type_whose_only_generic_arguments_are_lifetimes() {
    for (ty, original) in [
        (single(), "&Input<'_>"),
        (single(), "&'a Input<'a>"),
        (many(), "&[Input<'a>]"),
        (many(), "&Vec<Input<'_>>"),
    ] {
        assert_eq!(classify(&param(ty, original, false)), Borrow::Plain, "{original}");
    }
    let boxed = param(single(), "&Box<Input<'_>>", false);
    assert_eq!(classify(&boxed), Borrow::Pointed(Pointer::Box));
    for original in ["&Input<'static>", "&Input<String>"] {
        assert_eq!(
            classify(&param(single(), original, false)),
            Borrow::Unsupported,
            "{original}"
        );
    }
}

#[test]
fn should_keep_every_method_of_a_trait() {
    let method = MethodDef {
        name: "count".to_string(),
        params: vec![param(TypeRef::Vec(Box::new(TypeRef::Char)), "&'static [char]", false)],
        ..Default::default()
    };
    let api = ApiSurface {
        types: vec![crate::core::ir::TypeDef {
            name: "Counter".to_string(),
            is_trait: true,
            methods: vec![method],
            ..Default::default()
        }],
        ..ApiSurface::default()
    };
    assert!(omit_unlendable(&api, &ResolvedCrateConfig::default(), Language::Python).is_none());
}

#[test]
fn should_not_lend_a_generic_enum_or_a_type_the_binding_cannot_rebuild() {
    let known = |is_enum, buildable| {
        let mirrored = Mirrored {
            is_clone: true,
            is_enum,
            buildable,
        };
        AHashMap::from_iter([("Input", mirrored)])
    };
    let elided = param(single(), "&Input", false);
    let spelled = param(single(), "&Input<'_>", false);
    assert!(is_unlendable(&elided, &known(false, false)));
    assert!(is_unlendable(&spelled, &known(true, true)));
    assert!(!is_unlendable(&spelled, &known(false, true)));
    assert!(!is_unlendable(&elided, &known(true, true)));
}
