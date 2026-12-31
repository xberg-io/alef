use super::*;

#[test]
fn test_newtype_wrapper_resolved() {
    let source = r#"
        /// An element identifier.
        pub struct ElementId(String);

        /// A widget with an element id.
        pub struct Widget {
            pub id: ElementId,
            pub label: String,
        }
    "#;

    let surface = extract_from_source(source);

    let element_id = surface
        .types
        .iter()
        .find(|t| t.name == "ElementId")
        .expect("Newtype ElementId should be kept in types");
    assert!(element_id.fields.is_empty() || element_id.fields[0].name == "_0");

    let widget = surface
        .types
        .iter()
        .find(|t| t.name == "Widget")
        .expect("Widget should exist");
    assert!(!widget.is_opaque);
    assert_eq!(widget.fields.len(), 2);
    assert_eq!(widget.fields[0].name, "id");
    assert_eq!(
        widget.fields[0].ty,
        TypeRef::Named("ElementId".to_string()),
        "ElementId should be kept as Named reference"
    );
    assert_eq!(widget.fields[1].name, "label");
    assert_eq!(widget.fields[1].ty, TypeRef::String);
}

#[test]
fn test_newtype_wrapper_with_methods_not_resolved() {
    let source = r#"
        pub struct Token(String);

        impl Token {
            pub fn value(&self) -> &str {
                &self.0
            }
        }
    "#;

    let surface = extract_from_source(source);

    assert!(
        surface.types.iter().any(|t| t.name == "Token"),
        "Newtype with methods should be kept"
    );
}

#[test]
fn test_newtype_in_optional_and_vec_resolved() {
    let source = r#"
        pub struct Id(u64);

        pub struct Container {
            pub primary: Option<Id>,
            pub all_ids: Vec<Id>,
        }
    "#;

    let surface = extract_from_source(source);

    assert!(
        surface.types.iter().any(|t| t.name == "Id"),
        "Newtype Id should be kept in types"
    );

    let container = surface
        .types
        .iter()
        .find(|t| t.name == "Container")
        .expect("Container should exist");
    assert_eq!(container.fields[0].name, "primary");
    assert!(container.fields[0].optional);
    assert_eq!(
        container.fields[0].ty,
        TypeRef::Named("Id".to_string()),
        "Id should be kept as Named reference"
    );

    assert_eq!(container.fields[1].name, "all_ids");
    assert_eq!(
        container.fields[1].ty,
        TypeRef::Vec(Box::new(TypeRef::Named("Id".to_string())))
    );
}

#[test]
fn test_tuple_struct_wrapping_named_type_not_resolved() {
    let source = r#"
        pub struct RenderOptions {
            pub format: String,
        }

        pub struct RenderOptionsBuilder(RenderOptions);

        impl RenderOptionsBuilder {
            pub fn format(&mut self, fmt: String) -> &mut Self {
                self.0.format = fmt;
                self
            }
        }
    "#;

    let surface = extract_from_source(source);

    assert!(
        surface.types.iter().any(|t| t.name == "RenderOptionsBuilder"),
        "Tuple struct wrapping Named type should not be resolved away"
    );
}

#[test]
fn test_tuple_struct_wrapping_named_type_no_methods_not_resolved() {
    let source = r#"
        pub struct Inner {
            pub value: u32,
        }

        pub struct Wrapper(Inner);

        pub struct Consumer {
            pub item: Wrapper,
        }
    "#;

    let surface = extract_from_source(source);

    assert!(
        surface.types.iter().any(|t| t.name == "Wrapper"),
        "Tuple struct wrapping Named type should not be resolved even without methods"
    );

    let consumer = surface
        .types
        .iter()
        .find(|t| t.name == "Consumer")
        .expect("Consumer should exist");
    assert_eq!(
        consumer.fields[0].ty,
        TypeRef::Named("Wrapper".to_string()),
        "Wrapper reference should remain as Named"
    );
}

#[test]
fn wrapper_struct_alongside_per_element_struct_is_extracted() {
    let source = r#"
        #[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
        pub struct BatchScrapeResult {
            pub url: String,
            pub error: Option<String>,
        }

        #[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
        pub struct BatchScrapeResults {
            pub results: Vec<BatchScrapeResult>,
            pub total_count: usize,
            pub completed_count: usize,
            pub failed_count: usize,
        }

        impl From<Vec<BatchScrapeResult>> for BatchScrapeResults {
            fn from(results: Vec<BatchScrapeResult>) -> Self {
                let total_count = results.len();
                Self { results, total_count, completed_count: 0, failed_count: 0 }
            }
        }

        pub async fn batch_scrape(urls: Vec<String>) -> Result<BatchScrapeResults, MyError> {
            unimplemented!()
        }
    "#;

    let surface = extract_from_source(source);
    let names: Vec<&str> = surface.types.iter().map(|t| t.name.as_str()).collect();
    assert!(
        names.contains(&"BatchScrapeResult"),
        "per-element struct must be extracted; got: {names:?}"
    );
    assert!(
        names.contains(&"BatchScrapeResults"),
        "wrapper struct must be extracted; got: {names:?}"
    );

    let wrapper = surface
        .types
        .iter()
        .find(|t| t.name == "BatchScrapeResults")
        .expect("wrapper present");
    let field_names: Vec<&str> = wrapper.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(
        field_names,
        vec!["results", "total_count", "completed_count", "failed_count"]
    );
    assert!(!wrapper.is_opaque, "wrapper struct must not be opaque");

    let func = surface
        .functions
        .iter()
        .find(|f| f.name == "batch_scrape")
        .expect("batch_scrape extracted");
    assert_eq!(
        func.return_type,
        TypeRef::Named("BatchScrapeResults".into()),
        "return_type must resolve to Named, not String"
    );
}

#[test]
fn should_record_list_newtype_conversions_on_methods_as_on_functions() {
    let surface = extract_from_source(
        r#"
        pub struct Label(pub String);

        pub fn join(labels: &[Label]) -> Vec<Label> { Vec::new() }

        #[derive(Default)]
        pub struct Client;

        impl Client {
            pub fn join(&self, labels: &[Label]) -> Vec<Label> { Vec::new() }
        }
    "#,
    );

    let function = surface.functions.first().expect("the free function");
    let client = surface.types.iter().find(|t| t.name == "Client").expect("Client");
    let method = client.methods.first().expect("the method");

    assert!(function.params[0].newtype_wrapper.is_some());
    assert_eq!(method.params[0].newtype_wrapper, function.params[0].newtype_wrapper);
    assert_eq!(method.return_newtype_wrapper, function.return_newtype_wrapper);
}

#[test]
fn should_name_the_collection_only_for_a_borrowed_slice_of_newtypes() {
    let surface = extract_from_source(
        r#"
        pub struct Label(pub String);

        pub fn slice(labels: &[Label]) {}
        pub fn optional_slice(labels: Option<&[Label]>) {}
        pub fn set(labels: &std::collections::HashSet<Label>) {}
    "#,
    );
    let converted = |name: &str| {
        let function = surface.functions.iter().find(|f| f.name == name).expect("function");
        let param = &function.params[0];
        (
            crate::codegen::conversions::helpers::apply_param_newtype_to_core("labels", param).expect("newtype"),
            param.optional_borrow(),
        )
    };

    assert_eq!(
        converted("slice"),
        (
            "(labels).into_iter().map(|value| test_crate::Label(value)).collect::<Vec<_>>()".to_string(),
            "as_deref"
        )
    );
    assert!(converted("optional_slice").0.contains(".collect::<Vec<_>>()"));
    assert_eq!(converted("optional_slice").1, "as_deref");
    // The set is inferred from the borrow, so naming `Vec` would break it.
    assert!(converted("set").0.ends_with(".collect()"));
}
