use super::*;

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

#[test]
fn test_render_python_fn_sig_basic() {
    let func = make_function(
        "convert",
        vec![make_param("source", TypeRef::String, false)],
        TypeRef::String,
        false,
        None,
    );
    let sig = render_python_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "def convert(source: str) -> str");
}

#[test]
fn test_render_python_fn_sig_async() {
    let func = make_function("fetch", vec![], TypeRef::String, true, None);
    let sig = render_python_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "def fetch() -> str");
}

#[test]
fn test_render_python_fn_sig_optional_param() {
    let func = make_function(
        "search",
        vec![
            make_param("query", TypeRef::String, false),
            make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_python_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "def search(query: str, limit: int = None) -> list[str]");
}

#[test]
fn test_render_python_fn_sig_complex_return_type() {
    let func = make_function(
        "get_mapping",
        vec![],
        TypeRef::Map(
            Box::new(TypeRef::String),
            Box::new(TypeRef::Primitive(PrimitiveType::I32)),
        ),
        false,
        None,
    );
    let sig = render_python_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "def get_mapping() -> dict[str, int]");
}

#[test]
fn test_render_rust_fn_sig_basic() {
    let func = make_function(
        "convert",
        vec![make_ref_param("source", TypeRef::String, false)],
        TypeRef::String,
        false,
        None,
    );
    let sig = render_rust_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "pub fn convert(source: &str) -> String");
}

#[test]
fn test_render_rust_fn_sig_keeps_an_owned_string_param_owned() {
    let func = make_function(
        "convert",
        vec![make_param("source", TypeRef::String, false)],
        TypeRef::String,
        false,
        None,
    );
    let sig = render_rust_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "pub fn convert(source: String) -> String");
}

#[test]
fn test_render_rust_fn_sig_async() {
    let func = make_function("fetch", vec![], TypeRef::String, true, None);
    let sig = render_rust_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "pub async fn fetch() -> String");
}

#[test]
fn test_render_rust_fn_sig_optional_param() {
    let func = make_function(
        "search",
        vec![
            make_ref_param("query", TypeRef::String, false),
            make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_rust_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "pub fn search(query: &str, limit: Option<u32>) -> Vec<String>");
}

#[test]
fn test_render_rust_fn_sig_error_type_with_return() {
    let func = make_function(
        "parse",
        vec![make_ref_param("source", TypeRef::String, false)],
        TypeRef::Named("Ast".to_string()),
        false,
        Some("ParseError"),
    );
    let sig = render_rust_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "pub fn parse(source: &str) -> Result<Ast, ParseError>");
}

#[test]
fn test_render_rust_fn_sig_error_type_unit_return() {
    let func = make_function("save", vec![], TypeRef::Unit, false, Some("IoError"));
    let sig = render_rust_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "pub fn save() -> Result<(), IoError>");
}

#[test]
fn test_render_go_fn_sig_basic() {
    let func = make_function(
        "convert",
        vec![make_param("source", TypeRef::String, false)],
        TypeRef::String,
        false,
        None,
    );
    let sig = render_go_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "func Convert(source string) string");
}

#[test]
fn test_render_go_fn_sig_async() {
    let func = make_function("fetch", vec![], TypeRef::String, true, None);
    let sig = render_go_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "func Fetch() string");
}

#[test]
fn test_render_go_fn_sig_optional_param() {
    let func = make_function(
        "search",
        vec![make_param("limit", TypeRef::Primitive(PrimitiveType::U32), false)],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_go_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "func Search(limit uint32) []string");
}

#[test]
fn test_render_go_fn_sig_error_type_with_return() {
    let func = make_function(
        "parse",
        vec![make_param("source", TypeRef::String, false)],
        TypeRef::Named("Ast".to_string()),
        false,
        Some("ParseError"),
    );
    let sig = render_go_fn_sig(&func, TEST_PREFIX);
    // ~keep A Named return is pointer-wrapped in real Go -- see signatures.rs's
    // `go_return_type` (backends/go/type_map.rs's `go_optional_type`).
    assert_eq!(sig, "func Parse(source string) (*Ast, error)");
}

#[test]
fn test_render_go_fn_sig_error_type_unit_return() {
    let func = make_function("save", vec![], TypeRef::Unit, false, Some("IoError"));
    let sig = render_go_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "func Save() error");
}

#[test]
fn test_render_go_fn_sig_named_return_is_pointer_wrapped_even_when_infallible() {
    // Verified from source, not inference: `gen_function_wrapper`
    // (backends/go/gen_bindings/functions.rs) pointer-wraps a Named return unconditionally,
    // not only when the function is fallible. ~keep
    let func = make_function(
        "current_session",
        vec![],
        TypeRef::Named("Session".to_string()),
        false,
        None,
    );
    let sig = render_go_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "func CurrentSession() *Session");
}

/// ~keep Every generated Java free function crosses the FFI boundary through
/// `emit_method_header` (`gen_bindings/ffi_class/sync_functions.rs`), which renders
/// `ffi_method_signature.jinja` -- `"...({{ params }}) throws {{ exception_class }} {"` --
/// unconditionally, with no `error_type`-gated branch. `exception_class` is
/// `format!("{}Exception", class_name)`, i.e. the crate's FFI-facade class name, never the
/// function's own (possibly absent) domain error type. See `method_signatures.rs`'s Java
/// throws tests for the instance-method half of the same contract.
#[test]
fn test_render_java_fn_sig_basic() {
    let func = make_function(
        "convert",
        vec![make_param("source", TypeRef::String, false)],
        TypeRef::String,
        false,
        None,
    );
    let sig = render_java_fn_sig(&func, TEST_PREFIX, TEST_CRATE_NAME);
    assert_eq!(sig, "public static String convert(String source) throws HtmRsException");
}

#[test]
fn test_render_java_fn_sig_async() {
    let func = make_function("fetch", vec![], TypeRef::String, true, None);
    let sig = render_java_fn_sig(&func, TEST_PREFIX, TEST_CRATE_NAME);
    assert_eq!(sig, "public static String fetch() throws HtmRsException");
}

#[test]
fn test_render_java_fn_sig_optional_param() {
    let func = make_function(
        "search",
        vec![make_param("limit", TypeRef::Primitive(PrimitiveType::U32), false)],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_java_fn_sig(&func, TEST_PREFIX, TEST_CRATE_NAME);
    assert_eq!(
        sig,
        "public static List<String> search(int limit) throws HtmRsException"
    );
}

/// ~keep A domain `error_type` must not leak into the throws clause -- see the analogous
/// `method_signatures.rs` note. The class name always comes from `ffi_prefix`, never from
/// `func.error_type`.
#[test]
fn test_render_java_fn_sig_error_type() {
    let func = make_function(
        "parse",
        vec![make_param("source", TypeRef::String, false)],
        TypeRef::Named("Ast".to_string()),
        false,
        Some("ParseError"),
    );
    let sig = render_java_fn_sig(&func, TEST_PREFIX, TEST_CRATE_NAME);
    assert_eq!(sig, "public static Ast parse(String source) throws HtmRsException");
}

/// ~keep Positive control in the other direction: an infallible function (`error_type: None`)
/// must still declare `throws` -- the FFI crossing can fail even when the wrapped Rust
/// function cannot. A fix that only adds throws when `error_type.is_some()` would still fail
/// 59 of the 77 real signatures the task describes.
#[test]
fn test_render_java_fn_sig_declares_throws_even_when_infallible() {
    let func = make_function("current_version", vec![], TypeRef::String, false, None);
    let sig = render_java_fn_sig(&func, TEST_PREFIX, TEST_CRATE_NAME);
    assert_eq!(sig, "public static String currentVersion() throws HtmRsException");
}

#[test]
fn test_render_csharp_fn_sig_basic() {
    let func = make_function(
        "convert",
        vec![make_param("source", TypeRef::String, false)],
        TypeRef::String,
        false,
        None,
    );
    let sig = render_csharp_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "public static string Convert(string source)");
}

#[test]
fn test_render_csharp_fn_sig_async() {
    let func = make_function("fetch", vec![], TypeRef::String, true, None);
    let sig = render_csharp_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "public static async Task<string> FetchAsync()");
}

#[test]
fn test_render_csharp_fn_sig_optional_param() {
    let func = make_function(
        "search",
        vec![
            make_param("query", TypeRef::String, false),
            make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_csharp_fn_sig(&func, TEST_PREFIX);
    assert_eq!(
        sig,
        "public static List<string> Search(string query, uint? limit = null)"
    );
}

#[test]
fn test_render_csharp_fn_sig_complex_return_type() {
    let func = make_function(
        "get_mapping",
        vec![],
        TypeRef::Map(
            Box::new(TypeRef::String),
            Box::new(TypeRef::Primitive(PrimitiveType::I32)),
        ),
        false,
        None,
    );
    let sig = render_csharp_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "public static Dictionary<string, int> GetMapping()");
}

#[test]
fn test_param_list_python_optional_uses_none_default() {
    let func = make_function(
        "run",
        vec![
            make_param("input", TypeRef::String, false),
            make_param("config", TypeRef::Named("Config".to_string()), true),
        ],
        TypeRef::Unit,
        false,
        None,
    );
    let sig = render_python_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "def run(input: str, config: Config = None) -> None");
}

#[test]
fn test_param_list_node_optional_uses_question_mark() {
    let func = make_function(
        "run",
        vec![
            make_param("input", TypeRef::String, false),
            make_param("config", TypeRef::Named("Config".to_string()), true),
        ],
        TypeRef::Unit,
        false,
        None,
    );
    let sig = render_typescript_fn_sig(&func, Language::Node, TEST_PREFIX);
    assert_eq!(sig, "function run(input: string, config?: Config): void");
}

#[test]
fn test_param_list_go_no_optional_syntax() {
    let func = make_function(
        "run",
        vec![make_param("input", TypeRef::String, false)],
        TypeRef::Unit,
        false,
        None,
    );
    let sig = render_go_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "func Run(input string)");
}

#[test]
fn test_param_list_rust_string_params_use_refs() {
    let func = make_function(
        "process",
        vec![
            make_ref_param("name", TypeRef::String, false),
            make_ref_param("initial", TypeRef::Char, false),
            make_ref_param("data", TypeRef::Bytes, false),
        ],
        TypeRef::Unit,
        false,
        None,
    );
    let sig = render_rust_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "pub fn process(name: &str, initial: &str, data: &[u8])");
}

#[test]
fn test_param_list_php_uses_dollar_prefix() {
    let func = make_function(
        "search",
        vec![
            make_param("query", TypeRef::String, false),
            make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_php_fn_sig(&func, TEST_PREFIX);
    assert_eq!(
        sig,
        "public static function search(string $query, ?int $limit = null): array<string>"
    );
}

#[test]
fn test_render_kotlin_fn_sig_no_error_no_return() {
    let func = make_function(
        "run",
        vec![make_param("input", TypeRef::String, false)],
        TypeRef::Unit,
        false,
        None,
    );
    let sig = render_kotlin_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "fun run(input: String)");
}

#[test]
fn test_render_kotlin_fn_sig_with_optional_and_return() {
    let func = make_function(
        "search",
        vec![
            make_param("query", TypeRef::String, false),
            make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_kotlin_fn_sig(&func, TEST_PREFIX);
    assert_eq!(sig, "fun search(query: String, limit: Int? = null): List<String>");
}

#[test]
fn test_render_kotlin_fn_sig_with_error_emits_throws_annotation() {
    let func = make_function(
        "convert",
        vec![make_param("html", TypeRef::String, false)],
        TypeRef::String,
        false,
        Some("ConversionError"),
    );
    let sig = render_kotlin_fn_sig(&func, TEST_PREFIX);
    assert_eq!(
        sig,
        "@Throws(ConversionError::class)\nfun convert(html: String): String"
    );
}

#[test]
fn test_render_swift_fn_sig_no_error_no_return() {
    let func = make_function(
        "run",
        vec![make_param("input", TypeRef::String, false)],
        TypeRef::Unit,
        false,
        None,
    );
    let sig = render_swift_fn_sig(&func, TEST_PREFIX, &Default::default());
    assert_eq!(sig, "public static func run(input: String)");
}

#[test]
fn test_render_swift_fn_sig_with_optional_param_emits_nil_default() {
    let func = make_function(
        "search",
        vec![
            make_param("query", TypeRef::String, false),
            make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_swift_fn_sig(&func, TEST_PREFIX, &Default::default());
    assert_eq!(
        sig,
        "public static func search(query: String, limit: UInt32? = nil) -> [String]"
    );
}

#[test]
fn test_render_swift_fn_sig_with_error_emits_throws() {
    let func = make_function(
        "convert",
        vec![make_param("html", TypeRef::String, false)],
        TypeRef::String,
        false,
        Some("ConversionError"),
    );
    let sig = render_swift_fn_sig(&func, TEST_PREFIX, &Default::default());
    assert_eq!(sig, "public static func convert(html: String) throws -> String");
}

#[test]
fn a_swift_signature_throws_when_a_dto_return_is_converted() {
    let api = crate::core::ir::ApiSurface {
        types: vec![crate::core::ir::TypeDef {
            name: "DataUrl".to_string(),
            has_serde: true,
            fields: vec![crate::core::ir::FieldDef {
                name: "mime".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let func = make_function(
        "decode_data_url",
        vec![make_param("url", TypeRef::String, false)],
        TypeRef::Optional(Box::new(TypeRef::Named("DataUrl".to_string()))),
        false,
        None,
    );
    assert_eq!(
        render_swift_fn_sig(&func, TEST_PREFIX, &api),
        "public static func decodeDataUrl(url: String) throws -> DataUrl?"
    );
}

/// ~keep Every generated Dart free function is `Future<T>` (`Future<void>` for a `Unit`
/// return), never a bare `T` -- `emit_function`'s return-type branch
/// (`gen_bindings/functions.rs`) is `if matches!(f.return_type, TypeRef::Unit) {
/// "Future<void>" } else { format!("Future<{}>", ...) }`, with no `is_async` check: this is
/// unconditional because flutter_rust_bridge dispatches every non-`#[frb(sync)]` call across
/// the FFI boundary asynchronously, regardless of whether the wrapped Rust function is itself
/// `async fn`. `func.is_async` describes the *Rust* core signature and is the wrong oracle
/// here, same class of defect as Java's `error_type`-gated throws.
#[test]
fn test_render_dart_fn_sig_required_only() {
    let func = make_function(
        "run",
        vec![make_param("input", TypeRef::String, false)],
        TypeRef::Unit,
        false,
        None,
    );
    let sig = render_dart_fn_sig(&func, TEST_PREFIX, &crate::core::ir::ApiSurface::default());
    assert_eq!(sig, "Future<void> run(String input)");
}

/// ~keep Real Dart optional parameters are grouped in curly braces (`{int? limit}`, Dart's
/// named-optional syntax), not square brackets (positional-optional) -- `emit_function`'s
/// `params_str` match arm (`gen_bindings/functions.rs`) renders
/// `format!("{}, {{{}}}", required.join(", "), optional.join(", "))` for the mixed case.
/// `[int? limit]` is syntactically different Dart (positional-optional) from `{int? limit}`
/// (named-optional) -- a caller following the bracketed doc could not call the named form.
#[test]
fn test_render_dart_fn_sig_optional_param_uses_named_braces() {
    let func = make_function(
        "search",
        vec![
            make_param("query", TypeRef::String, false),
            make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_dart_fn_sig(&func, TEST_PREFIX, &crate::core::ir::ApiSurface::default());
    assert_eq!(sig, "Future<List<String>> search(String query, {int? limit})");
}

/// ~keep Guards the "all-optional" shape of the same real-backend match: when every parameter
/// is optional, the whole list is wrapped in one `{}` group with no leading required params
/// or comma -- `(true, false) => format!("{{{}}}", optional.join(", "))`.
#[test]
fn test_render_dart_fn_sig_all_optional_params_use_single_named_braces_group() {
    let func = make_function(
        "search",
        vec![
            make_param("query", TypeRef::String, true),
            make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true),
        ],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        None,
    );
    let sig = render_dart_fn_sig(&func, TEST_PREFIX, &crate::core::ir::ApiSurface::default());
    assert_eq!(sig, "Future<List<String>> search({String? query, int? limit})");
}

#[test]
fn test_render_zig_fn_sig_no_error() {
    let func = make_function(
        "search",
        vec![make_param("query", TypeRef::String, false)],
        TypeRef::Primitive(PrimitiveType::U32),
        false,
        None,
    );
    let sig = render_zig_fn_sig(&func, TEST_PREFIX, &ApiSurface::default());
    assert_eq!(sig, "pub fn search(query: []const u8) u32");
}

#[test]
fn test_render_zig_fn_sig_with_error_emits_error_union() {
    let func = make_function(
        "convert",
        vec![make_param("html", TypeRef::String, false)],
        TypeRef::String,
        false,
        Some("ConversionError"),
    );
    let sig = render_zig_fn_sig(&func, TEST_PREFIX, &ApiSurface::default());
    assert_eq!(sig, "pub fn convert(html: []const u8) ConversionError![]u8");
}

#[test]
fn test_render_zig_fn_sig_optional_param_prefixes_question_mark() {
    let func = make_function(
        "search",
        vec![make_param("limit", TypeRef::Primitive(PrimitiveType::U32), true)],
        TypeRef::Unit,
        false,
        None,
    );
    let sig = render_zig_fn_sig(&func, TEST_PREFIX, &ApiSurface::default());
    assert_eq!(sig, "pub fn search(limit: ?u32) void");
}

/// ~keep A `Named` parameter/return referring to a non-opaque DTO does not cross the Zig
/// wrapper boundary as its struct type -- `zig_param_type`/`zig_return_type`
/// (backends/zig/gen_bindings/functions.rs) serialise it to JSON-encoded `[]const u8`/`[]u8`
/// instead, because the FFI only ever hands a struct across as a scalar opaque handle
/// constructed from JSON. Before `zig_boundary_param_type`/`zig_boundary_return_type` existed,
/// `render_zig_fn_sig` asked the same generic `doc_type` every other language uses, which has
/// no notion of opacity and always spelled a `Named` type by its Rust name -- documenting an
/// API `alef build` never emits.
#[test]
fn test_render_zig_fn_sig_named_struct_param_and_return_serialize_to_bytes() {
    let func = make_function(
        "normalize",
        vec![make_param("options", TypeRef::Named("ParseOptions".to_string()), false)],
        TypeRef::Named("ParseOutput".to_string()),
        false,
        None,
    );
    let api = ApiSurface {
        types: vec![
            crate::core::ir::TypeDef {
                name: "ParseOptions".to_string(),
                is_opaque: false,
                has_serde: true,
                ..Default::default()
            },
            crate::core::ir::TypeDef {
                name: "ParseOutput".to_string(),
                is_opaque: false,
                has_serde: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let sig = render_zig_fn_sig(&func, TEST_PREFIX, &api);
    assert_eq!(sig, "pub fn normalize(options: []const u8) []u8");
}

/// ~keep Positive control for the test above: an opaque handle type keeps its real type name
/// at the wrapper boundary -- only a non-opaque struct DTO serializes to bytes. Distinguishes
/// "every `Named` type becomes bytes" (wrong, would make this test fail the same way) from the
/// actual rule, which is opacity-gated.
#[test]
fn test_render_zig_fn_sig_named_opaque_return_keeps_its_type_name() {
    let func = make_function(
        "current_session",
        vec![],
        TypeRef::Named("Session".to_string()),
        false,
        None,
    );
    let api = ApiSurface {
        types: vec![crate::core::ir::TypeDef {
            name: "Session".to_string(),
            is_opaque: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let sig = render_zig_fn_sig(&func, TEST_PREFIX, &api);
    assert_eq!(sig, "pub fn current_session() Session");
}

#[test]
fn test_render_method_signature_kotlin_static_emits_jvmstatic() {
    let method = make_method(
        "default",
        vec![],
        TypeRef::Named("ParseOptions".into()),
        false,
        true,
        None,
    );
    let sig = render_method_signature(&method, "ParseOptions", Language::Kotlin, TEST_PREFIX);
    assert_eq!(sig, "@JvmStatic\nfun default(): ParseOptions");
}

#[test]
fn test_render_method_signature_swift_instance_with_throws() {
    let method = make_method(
        "apply_update",
        vec![make_param("update", TypeRef::Named("ParseOptionsUpdate".into()), false)],
        TypeRef::Unit,
        false,
        false,
        Some("ConversionError"),
    );
    let sig = render_method_signature(&method, "ParseOptions", Language::Swift, TEST_PREFIX);
    assert_eq!(sig, "public func applyUpdate(update: ParseOptionsUpdate) throws");
}

#[test]
fn a_swift_call_whose_argument_the_bridge_rejects_is_documented_as_throwing() {
    for ty in [TypeRef::Json, TypeRef::Char] {
        let params = vec![make_param("value", ty, false)];
        let method = make_method("apply", params.clone(), TypeRef::Unit, false, false, None);
        let sig = render_method_signature(&method, "ParseOptions", Language::Swift, TEST_PREFIX);
        assert!(sig.ends_with(") throws"), "{sig}");
        let example =
            crate::docs::examples::render_method_example(&method, "ParseOptions", Language::Swift, TEST_PREFIX);
        assert!(example.contains("try "), "{example}");

        let func = make_function("apply", params, TypeRef::Unit, false, None);
        let sig = render_swift_fn_sig(&func, TEST_PREFIX, &Default::default());
        assert!(sig.ends_with(") throws"), "{sig}");
        let example = crate::docs::examples::render_function_example(&func, Language::Swift, TEST_PREFIX, "demo");
        assert!(example.contains("try "), "{example}");
    }
    let api = crate::core::ir::ApiSurface {
        enums: vec![crate::core::ir::EnumDef {
            name: "Mode".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let params = vec![make_param("mode", TypeRef::Named("Mode".to_string()), false)];
    let func = make_function("apply", params, TypeRef::Unit, false, None);
    let sig = render_swift_fn_sig(&func, TEST_PREFIX, &api);
    assert!(sig.ends_with(") throws"), "{sig}");
    let example =
        crate::docs::examples::render_function_example_with_api(&func, Language::Swift, TEST_PREFIX, "demo", &api, "");
    assert!(example.contains("try "), "{example}");
}

#[test]
fn a_swift_example_uses_try_whenever_its_signature_throws() {
    let api = crate::core::ir::ApiSurface {
        types: vec![crate::core::ir::TypeDef {
            name: "Options".to_string(),
            has_serde: true,
            fields: vec![crate::core::ir::FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let dto = || TypeRef::Named("Options".to_string());
    for (params, return_type) in [
        (vec![make_param("options", dto(), false)], TypeRef::Unit),
        (vec![], dto()),
    ] {
        let method = make_method("apply", params.clone(), return_type.clone(), false, false, None);
        let sig = render_method_signature_with_override(
            &method,
            "Engine",
            Language::Swift,
            TEST_PREFIX,
            TEST_CRATE_NAME,
            None,
            &api,
        );
        assert!(sig.contains(" throws"), "{sig}");
        let example = crate::docs::examples::render_method_example_with_override(
            &method,
            "Engine",
            Language::Swift,
            TEST_PREFIX,
            None,
            &api,
        );
        assert!(example.contains("try "), "{example}");

        let func = make_function("apply", params, return_type, false, None);
        let sig = render_swift_fn_sig(&func, TEST_PREFIX, &api);
        assert!(sig.contains(" throws"), "{sig}");
        let example = crate::docs::examples::render_function_example_with_api(
            &func,
            Language::Swift,
            TEST_PREFIX,
            "demo",
            &api,
            "",
        );
        assert!(example.contains("try "), "{example}");
    }
}

#[test]
fn a_swift_async_example_awaits_after_try() {
    let func = make_function("fetch", vec![], TypeRef::String, true, None);
    let example = crate::docs::examples::render_function_example(&func, Language::Swift, TEST_PREFIX, "demo");
    assert!(example.contains("let result = try await "), "{example}");
    let method = make_method("fetch", vec![], TypeRef::String, true, false, None);
    let example = crate::docs::examples::render_method_example(&method, "Engine", Language::Swift, TEST_PREFIX);
    assert!(example.contains("let result = try await "), "{example}");
}

/// ~keep Same unconditional `Future<T>` wrap as `render_dart_fn_sig` -- see that test's note.
/// flutter_rust_bridge dispatches instance methods across the FFI boundary the same way it
/// dispatches free functions, so this is not gated on `method.is_async` either.
#[test]
fn test_render_method_signature_dart_instance_method() {
    let method = make_method(
        "classify_link",
        vec![make_param("href", TypeRef::String, false)],
        TypeRef::Named("LinkType".into()),
        false,
        false,
        None,
    );
    let sig = render_method_signature(&method, "LinkMetadata", Language::Dart, TEST_PREFIX);
    assert_eq!(sig, "Future<LinkType> classifyLink(String href)");
}

/// ~keep Positive control: the `Future<>` wrap is not tied to `is_static` either -- a static
/// Dart factory still crosses the same async FFI dispatch. Distinguishes this defect class
/// (uniform-wrong-in-one-direction, like Java's throws) from the receiver defect class
/// (Elixir/Go), where `is_static` is exactly the gate that must flip the rendering.
#[test]
fn test_render_method_signature_dart_static_method_still_wraps_future() {
    let method = make_method(
        "create",
        vec![make_param("name", TypeRef::String, false)],
        TypeRef::Named("Document".to_string()),
        false,
        true,
        None,
    );
    let sig = render_method_signature(&method, "Document", Language::Dart, TEST_PREFIX);
    assert_eq!(sig, "static Future<Document> create(String name)");
}

#[test]
fn test_render_method_signature_zig_instance_includes_self_receiver() {
    let method = make_method(
        "warnings",
        vec![],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        false,
        None,
    );
    let sig = render_method_signature(&method, "ParseOutput", Language::Zig, TEST_PREFIX);
    assert_eq!(sig, "pub fn warnings(self: *const ParseOutput) []u8");
}

/// ~keep Omitting `self` was only half of it. The Zig backend emits a static method as a
/// *top-level* function named `{method_snake}_{type_snake}`
/// (`emit_opaque_static_method` -> `opaque_static_signature.jinja`), so the bare
/// `pub fn create()` this test used to pin named a symbol that occurs nowhere in the emitted
/// module -- and, because Zig methods only exist on opaque handles at all, there is no second
/// shape it could have been describing.
#[test]
fn test_render_method_signature_zig_static_omits_self_and_suffixes_the_type() {
    let method = make_method(
        "create",
        vec![],
        TypeRef::Named("ParseOptions".into()),
        false,
        true,
        None,
    );
    let sig = render_method_signature(&method, "ParseOptions", Language::Zig, TEST_PREFIX);
    assert_eq!(sig, "pub fn create_parse_options() ParseOptions");
}

#[test]
fn test_render_method_signature_kotlin_android_names_only_declared_error_classes() {
    let api = ApiSurface {
        errors: vec![crate::core::ir::ErrorDef {
            exception_base: None,
            name: "ConversionError".to_string(),
            rust_path: "sample::ConversionError".to_string(),
            original_rust_path: String::new(),
            variants: Vec::new(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        ..Default::default()
    };
    let signature = |error_type: &str| {
        let method = make_method(
            "convert",
            vec![make_param("html", TypeRef::String, false)],
            TypeRef::String,
            false,
            true,
            Some(error_type),
        );
        render_method_signature_with_override(
            &method,
            "Converter",
            Language::KotlinAndroid,
            TEST_PREFIX,
            "demo",
            None,
            &api,
        )
    };

    assert_eq!(
        signature("ConversionError"),
        "@Throws(ConversionError::class)\n@JvmStatic\nfun convert(html: String): String"
    );
    for undeclared in ["anyhow::Error", "String"] {
        assert!(
            signature(undeclared).starts_with("@Throws(DemoBridgeException::class)\n"),
            "{undeclared}: {}",
            signature(undeclared)
        );
    }
}
