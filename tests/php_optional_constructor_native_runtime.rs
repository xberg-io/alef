use alef::backends::php::PhpBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::DefaultValue;
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/mise_task.rs"]
mod mise_task;

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_preserve_legacy_php_constructor_without_serde() {
    run_constructor_probe(false);
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_preserve_optional_php_constructor_defaults_with_serde() {
    run_constructor_probe(true);
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_construct_with_the_rust_defaults_when_constructor_defaults_is_set() {
    let fixture = tempfile::tempdir().unwrap();
    let core = format!(
        "{}\n{}",
        core_source(),
        r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Item { pub name: String }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Defaulted {
    pub retries: u32,
    pub label: String,
    pub details: BlockDetails,
    pub nickname: Option<String>,
    pub items: Vec<Item>,
    pub payload: serde_json::Value,
    pub timeout: std::time::Duration,
    pub body: Vec<u8>,
}
impl Default for Defaulted {
    fn default() -> Self {
        Self {
            retries: 3,
            label: "x".to_string(),
            details: BlockDetails::default(),
            nickname: Some("n".to_string()),
            items: Vec::new(),
            payload: serde_json::Value::default(),
            timeout: std::time::Duration::from_millis(250),
            body: Vec::new(),
        }
    }
}
"#
    );
    let generated = generate(
        fixture.path(),
        &core,
        true,
        "[crates.php]\nconstructor_defaults = true\n",
    );
    let library = build_extension(
        fixture.path(),
        &format!(
            "{generated}\npub mod fixture {{ pub mod core {{ {} }} }}",
            core.replace("#[alef(legacy_constructor_fields = [\"url\"])]", "")
        ),
    );
    let output = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-r")
        .arg(
            r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
$empty = new Fixture\Defaulted();
check($empty->retries === 3 && $empty->label === 'x' && $empty->nickname === 'n', 'scalar defaults');
check($empty->timeout === 250 && $empty->getItems() === [] && $empty->getBody() === '', 'other defaults');
check($empty->getPayload() === 'null', 'json default');
$set = new Fixture\Defaulted(
    nickname: 'm',
    items: [new Fixture\Item(name: 'i')],
    payload: '{"a":1}',
    timeout: 5,
    body: "a\0b",
);
check($set->retries === 3 && $set->label === 'x', 'untouched defaults');
check($set->nickname === 'm' && $set->timeout === 5 && $set->getBody() === "a\0b", 'supplied scalars');
check(count($set->getItems()) === 1 && $set->getItems()[0]->name === 'i', 'supplied structs');
check($set->getPayload() === '{"a":1}', 'supplied json');
check((new Fixture\Defaulted(nickname: null))->nickname === 'n', 'null counts as omitted');
echo "defaults passed\n";
"#,
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "defaults passed\n");
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_or_throw_on_php_enum_arguments_whose_enum_has_a_default() {
    let fixture = tempfile::tempdir().unwrap();
    let core = format!("{}\n{}", core_source(), ENUM_CORE);
    let generated = generate(fixture.path(), &core, true, "");
    let library = build_extension(
        fixture.path(),
        &format!(
            "{generated}\npub mod fixture {{ pub mod core {{ {} }} }}",
            core.replace("#[alef(legacy_constructor_fields = [\"url\"])]", "")
        ),
    );
    let output = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-r")
        .arg(ENUM_PROBE)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "enum arguments passed\n");
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_omitted_wrapped_fields_as_the_rust_defaults() {
    probe_omitted_keys(WRAPPED_DEFAULT_CORE, WRAPPED_DEFAULT_PROBE);
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_an_omitted_list_of_newtypes_as_empty() {
    probe_omitted_keys(NEWTYPE_LIST_CORE, NEWTYPE_LIST_PROBE);
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_omitted_bare_default_fields_as_their_own_default_not_the_owners() {
    probe_omitted_keys(OWNER_DEFAULT_CORE, OWNER_DEFAULT_PROBE);
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_omitted_enum_and_newtype_fields_through_their_serde_default_functions() {
    probe_omitted_keys(DEFAULT_PATH_CORE, DEFAULT_PATH_PROBE);
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_through_the_core_type_when_it_has_cfg_fields_and_a_wire_struct() {
    probe_extension(XBERG_CORE, XBERG_PROBE, "features = [\"html\"]\n");
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_omitted_keys_through_private_and_owner_default_functions() {
    probe_omitted_keys(DEFAULT_FN_CORE, DEFAULT_FN_PROBE);
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_through_a_core_type_that_derives_deserialize_alone() {
    probe_omitted_keys(DESERIALIZE_ONLY_CORE, DESERIALIZE_ONLY_PROBE);
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_the_wire_shapes_of_the_core_type() {
    probe_omitted_keys(WIRE_CORE, WIRE_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_convert_lists_and_maps_of_durations() {
    probe_omitted_keys(DURATIONS_CORE, DURATIONS_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_convert_the_keys_of_duration_maps() {
    probe_omitted_keys(DURATION_KEYS_CORE, DURATION_KEYS_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_build_optional_maps_of_bytes_and_json_with_integer_keys() {
    probe_omitted_keys(OPTIONAL_MAPS_CORE, OPTIONAL_MAPS_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_throw_an_exception_from_from_json_for_a_number_out_of_range() {
    probe_omitted_keys(HUGE_JSON_CORE, HUGE_JSON_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_rename_the_keys_of_the_only_variant_that_has_any() {
    probe_omitted_keys(ONE_RENAMED_VARIANT_CORE, ONE_RENAMED_VARIANT_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_wrap_json_newtypes_on_a_method_receiver() {
    probe_omitted_keys(JSON_NEWTYPES_CORE, JSON_NEWTYPES_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_pass_and_return_json_maps_keyed_by_a_unit_enum() {
    probe_omitted_keys(ENUM_JSON_CORE, ENUM_JSON_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_keep_json_values_on_a_method_receiver() {
    probe_omitted_keys(JSON_RECEIVER_CORE, JSON_RECEIVER_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_pass_and_return_maps_of_json_values() {
    probe_omitted_keys(JSON_MAPS_CORE, JSON_MAPS_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_check_the_integers_of_enum_json_and_bytes_maps() {
    probe_omitted_keys(CHECKED_MAPS_CORE, CHECKED_MAPS_PROBE);
}

#[test]
#[ignore = "requires PHP development headers"]
fn should_convert_the_keys_and_values_of_integer_maps() {
    probe_omitted_keys(INTEGER_MAPS_CORE, INTEGER_MAPS_PROBE);
}

fn probe_omitted_keys(extra: &str, probe: &str) {
    probe_extension(extra, probe, "");
}

/// Builds the extension for `core_source()` plus `extra` and runs `probe` against it.
fn probe_extension(extra: &str, probe: &str, crate_config: &str) {
    let fixture = tempfile::tempdir().unwrap();
    let core = format!("{}\n{}", core_source(), extra);
    let config = format!("{crate_config}[crates.php]\nconstructor_defaults = true\n");
    let generated = generate(fixture.path(), &core, true, &config)
        // Here the core is a module of the extension rather than a crate of its own. ~keep
        .replace("mod serde_defaults {", "mod serde_defaults {\n    use super::fixture;");
    let library = build_extension(
        fixture.path(),
        &format!(
            "{generated}\npub mod fixture {{ pub mod core {{ {} }} }}",
            core.replace("#[alef(legacy_constructor_fields = [\"url\"])]", "")
        ),
    );
    let output = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-r")
        .arg(probe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "omitted keys passed\n");
}

const XBERG_CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum OcrMode { #[default] Auto, ScannedPages { min_confidence: f64 } }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SecurityLimits { pub max_archive_size: usize, pub max_depth: usize }
impl Default for SecurityLimits { fn default() -> Self { Self { max_archive_size: 100, max_depth: 5 } } }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Chunk { #[serde(default)] pub max_chars: u32 }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(try_from = "Wire")]
pub struct Extraction {
    #[serde(default)] pub ocr_mode: OcrMode,
    #[serde(default)] pub security_limits: Option<SecurityLimits>,
    #[serde(default)] pub chunks: Vec<Chunk>,
    #[serde(default)] pub named: std::collections::HashMap<String, Chunk>,
    #[cfg(feature = "html")]
    #[serde(default)] pub html_options: Option<Chunk>,
    #[serde(default)] pub timeout_secs: u64,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    #[serde(default)] ocr_mode: OcrMode,
    #[serde(default)] security_limits: Option<SecurityLimits>,
    #[serde(default)] chunks: Vec<Chunk>,
    #[serde(default)] named: std::collections::HashMap<String, Chunk>,
    #[cfg(feature = "html")]
    #[serde(default)] html_options: Option<Chunk>,
    timeout_secs: Option<u64>,
}
impl TryFrom<Wire> for Extraction {
    type Error = String;
    fn try_from(w: Wire) -> Result<Self, String> {
        Ok(Self {
            ocr_mode: w.ocr_mode,
            security_limits: w.security_limits,
            chunks: w.chunks,
            named: w.named,
            #[cfg(feature = "html")]
            html_options: w.html_options,
            timeout_secs: w.timeout_secs.unwrap_or(60),
        })
    }
}
impl Default for Extraction {
    fn default() -> Self {
        Self {
            ocr_mode: OcrMode::Auto,
            security_limits: None,
            chunks: Vec::new(),
            named: Default::default(),
            #[cfg(feature = "html")]
            html_options: None,
            timeout_secs: 60,
        }
    }
}
pub fn describe(e: Extraction) -> String {
    let mode = match e.ocr_mode {
        OcrMode::Auto => "auto".to_string(),
        OcrMode::ScannedPages { min_confidence } => format!("scanned {min_confidence}"),
    };
    let limits = e.security_limits.map_or("none".to_string(), |l| format!("{}/{}", l.max_archive_size, l.max_depth));
    let chunks: Vec<u32> = e.chunks.iter().map(|c| c.max_chars).collect();
    let mut named: Vec<String> = e.named.iter().map(|(k, c)| format!("{k}={}", c.max_chars)).collect();
    named.sort();
    #[cfg(feature = "html")]
    let html = e.html_options.map_or(0, |c| c.max_chars);
    format!("{mode} {limits} {chunks:?} {named:?} {html} {}", e.timeout_secs)
}
"#;

const XBERG_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
function decoded(string $json): string { return Fixture\FixtureApi::describe(Fixture\Extraction::from_json($json)); }
function same(string $json, string $expected): void {
    $actual = decoded($json);
    check($actual === $expected, "$json gave '$actual', expected '$expected'");
}
function refused(string $json): void {
    try { Fixture\Extraction::from_json($json); } catch (Exception $e) { return; }
    throw new Exception("accepted $json");
}
$default = Fixture\Extraction::from_json('{}');
check($default->getOcrMode()->mode_tag === 'auto', "tag '{$default->getOcrMode()->mode_tag}'");
check((new Fixture\Extraction())->getOcrMode()->mode_tag === 'auto', 'constructed tag');
same('{}', 'auto none [] [] 0 60');
same(
    '{"ocrMode":{"mode":"scanned_pages","min_confidence":0.5},"securityLimits":{"maxArchiveSize":7},'
    . '"chunks":[{"maxChars":3}],"named":{"maxChars":{"maxChars":4}},"htmlOptions":{"maxChars":9},"timeoutSecs":2}',
    'scanned 0.5 7/5 [3] ["maxChars=4"] 9 2',
);
same(
    '{"ocr_mode":{"mode":"auto"},"security_limits":{"max_depth":1},"html_options":{"max_chars":8},"timeout_secs":3}',
    'auto 100/1 [] [] 8 3',
);
refused('{"unknown":1}');
refused('{"securityLimits":{"maxArchiveSize":-1}}');
echo "omitted keys passed\n";
"#;

const DESERIALIZE_ONLY_CORE: &str = r#"
#[derive(Clone, serde::Deserialize)]
pub struct Limits {
    pub name: String,
    #[serde(default)] pub count: u32,
    #[serde(default = "seven")] pub depth: u32,
}
impl Default for Limits {
    fn default() -> Self { Self { name: String::new(), count: 9, depth: 9 } }
}
fn seven() -> u32 { 7 }
"#;

const DESERIALIZE_ONLY_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
$decoded = Fixture\Limits::from_json('{"name":"n"}');
check($decoded->count === 0, "number {$decoded->count}");
check($decoded->depth === 7, "private function {$decoded->depth}");
try { Fixture\Limits::from_json('{}'); $refused = false; } catch (Exception $e) { $refused = true; }
check($refused, 'a missing required field was accepted');
echo "omitted keys passed\n";
"#;

const DEFAULT_FN_CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Level { #[default] Low, High }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Chunk { pub max_chars: u32 }
fn seven() -> u32 { 7 }
fn high() -> Level { Level::High }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Review {
    pub name: String,
    #[serde(default = "seven")] pub count: u32,
    #[serde(default = "high")] pub level: Level,
    #[serde(default = "Review::make")] pub chunk: Chunk,
}
impl Default for Review {
    fn default() -> Self { Self { name: String::new(), count: 9, level: Level::Low, chunk: Chunk::default() } }
}
impl Review { pub fn make() -> Chunk { Chunk { max_chars: 42 } } }
"#;

const DEFAULT_FN_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
$decoded = Fixture\Review::from_json('{"name":"n"}');
check($decoded->count === 7, "private function number {$decoded->count}");
check($decoded->level === 'High', "private function enum '{$decoded->level}'");
check($decoded->getChunk()->maxChars === 42, "owner function struct {$decoded->getChunk()->maxChars}");
try { Fixture\Review::from_json('{}'); $refused = false; } catch (Exception $e) { $refused = true; }
check($refused, 'a missing required field was accepted');
echo "omitted keys passed\n";
"#;

const NEWTYPE_LIST_CORE: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Id(pub u32);
impl Default for Id { fn default() -> Self { Self(4) } }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Batch {
    #[serde(default)] pub ids: Vec<Id>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Order {
    pub name: String,
    #[serde(default)] pub ids: Vec<Id>,
}
pub fn total(batch: Batch) -> u32 { batch.ids.iter().map(|id| id.0).sum() }
"#;

const NEWTYPE_LIST_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
check(Fixture\Batch::from_json('{}')->ids === [], 'list with an owner default');
check(Fixture\Order::from_json('{"name":"n"}')->ids === [], 'list without an owner default');
check(Fixture\FixtureApi::total(Fixture\Batch::from_json('{"ids":[1,2]}')) === 3, 'supplied');
echo "omitted keys passed\n";
"#;

const OWNER_DEFAULT_CORE: &str = r#"
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Level { Low, High }
impl Default for Level { fn default() -> Self { Level::High } }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Manual {
    #[serde(default)] pub level: Level,
    #[serde(default)] pub count: u32,
    #[serde(default)] pub name: String,
    #[serde(default)] pub enabled: bool,
}
impl Default for Manual {
    fn default() -> Self { Self { level: Level::Low, count: 9, name: "owner".to_string(), enabled: true } }
}
"#;

const OWNER_DEFAULT_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
$decoded = Fixture\Manual::from_json('{}');
check($decoded->level === 'High', "unit enum '{$decoded->level}'");
check($decoded->count === 0, "number {$decoded->count}");
check($decoded->name === '', "string '{$decoded->name}'");
check($decoded->enabled === false, 'bool');
$built = new Fixture\Manual();
check($built->level === 'Low' && $built->count === 9 && $built->name === 'owner', 'construction keeps the owner');
echo "omitted keys passed\n";
"#;

const DEFAULT_PATH_CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Mode { #[default] Auto, Pages { first: u32 } }
impl Mode { pub fn pages() -> Self { Mode::Pages { first: 3 } } }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Level { #[default] Low, High }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Retries(pub u64);
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Paths {
    #[serde(default = "Mode::pages")] pub own: Mode,
    #[serde(default = "Paths::pages_mode")] pub by_owner: Mode,
    #[serde(default = "Paths::high")] pub level: Level,
    #[serde(default = "Paths::seven")] pub retries: Retries,
}
impl Paths {
    pub fn pages_mode() -> Mode { Mode::Pages { first: 8 } }
    pub fn high() -> Level { Level::High }
    pub fn seven() -> Retries { Retries(7) }
}
"#;

const DEFAULT_PATH_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
$decoded = Fixture\Paths::from_json('{}');
check($decoded->getOwn()->mode_tag === 'pages', "enum function '{$decoded->getOwn()->mode_tag}'");
check($decoded->getByOwner()->mode_tag === 'pages', "owner function '{$decoded->getByOwner()->mode_tag}'");
check($decoded->level === 'High', "unit enum '{$decoded->level}'");
check($decoded->retries === 7, "newtype {$decoded->retries}");
echo "omitted keys passed\n";
"#;

const WRAPPED_DEFAULT_CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Mode { #[default] Auto, Pages { first: u32 } }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source { Local { depth: u32 }, Remote }
impl Default for Source { fn default() -> Self { Source::Local { depth: 7 } } }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Level { Low, High }
impl Default for Level { fn default() -> Self { Level::High } }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Retries(pub u64);
impl Default for Retries { fn default() -> Self { Self(5) } }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Label(pub String);
impl Default for Label { fn default() -> Self { Self("core".to_string()) } }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Extraction {
    #[serde(default)] pub mode: Mode,
    #[serde(default)] pub source: Source,
    #[serde(default)] pub level: Level,
    #[serde(default)] pub retries: Retries,
    #[serde(default)] pub label: Label,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Request {
    pub name: String,
    #[serde(default)] pub mode: Mode,
    #[serde(default)] pub source: Source,
    #[serde(default)] pub level: Level,
    #[serde(default)] pub retries: Retries,
    #[serde(default)] pub label: Label,
}
pub fn describe(extraction: Extraction) -> String {
    let mode = match extraction.mode {
        Mode::Auto => "auto".to_string(),
        Mode::Pages { first } => format!("pages {first}"),
    };
    let source = match extraction.source {
        Source::Local { depth } => format!("local {depth}"),
        Source::Remote => "remote".to_string(),
    };
    let level = match extraction.level { Level::Low => "low", Level::High => "high" };
    format!("{mode}, {source}, {level}, {}, {}", extraction.retries.0, extraction.label.0)
}
"#;

const WRAPPED_DEFAULT_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
function same(object $actual, string $case): void {
    check($actual->getMode()->mode_tag === 'auto', "$case: tagged union tag '{$actual->getMode()->mode_tag}'");
    check($actual->getSource()->kind_tag === 'local', "$case: data default tag '{$actual->getSource()->kind_tag}'");
    check($actual->level === 'High', "$case: unit enum '{$actual->level}'");
    check($actual->retries === 5, "$case: number newtype {$actual->retries}");
    check($actual->label === 'core', "$case: string newtype '{$actual->label}'");
}
same(new Fixture\Extraction(), 'construction');
same(Fixture\Extraction::from_json('{}'), 'decoding');
same(Fixture\Request::from_json('{"name":"n"}'), 'decoding without an owner default');
$omitted = Fixture\FixtureApi::describe(Fixture\Extraction::from_json('{}'));
check($omitted === 'auto, local 7, high, 5, core', "core values: $omitted");
$set = Fixture\FixtureApi::describe(Fixture\Extraction::from_json(
    '{"mode":{"mode":"pages","first":2},"source":{"kind":"remote"},"level":"Low","retries":1,"label":"mine"}'
));
check($set === 'pages 2, remote, low, 1, mine', "supplied: $set");
echo "omitted keys passed\n";
"#;

const WIRE_CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Chunk { #[serde(default)] pub max_chars: u32 }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Endpoint { #[serde(default)] pub base_url: String }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Backend { #[default] Local, Remote(Endpoint) }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Tagged { #[serde(default)] pub backend: Backend, #[serde(default)] pub retries: u32 }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Extra { #[serde(default)] pub max_depth: u32 }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Flat { #[serde(flatten)] pub extra: Extra, #[serde(default)] pub retries: u32 }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Keyed {
    #[serde(default)] pub labels: std::collections::HashMap<String, String>,
    #[serde(flatten)] pub profiles: std::collections::HashMap<String, Chunk>,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Size { #[default] Auto, Fixed(Chunk) }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Adjacent { #[serde(default)] pub size: Size }
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Timed {
    #[serde(default)] pub wait: std::time::Duration,
    #[serde(default = "Timed::limit")] pub limit: std::time::Duration,
    pub step: Option<std::time::Duration>,
}
impl Timed { fn limit() -> std::time::Duration { std::time::Duration::from_millis(1500) } }
impl Default for Timed {
    fn default() -> Self {
        Self { wait: std::time::Duration::from_secs(9), limit: std::time::Duration::from_secs(8), step: None }
    }
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Job {
    #[default] Idle,
    Run { max_wait: std::time::Duration, page_size: u32 },
    Batch { delays: Vec<std::time::Duration>, grace: Option<std::time::Duration> },
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Queued { #[serde(default)] pub job: Job }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Graced {
    #[serde(default, deserialize_with = "Graced::seconds")] pub grace: std::time::Duration,
    #[serde(default)] pub wait: std::time::Duration,
}
impl Graced {
    fn seconds<'de, D: serde::Deserializer<'de>>(d: D) -> Result<std::time::Duration, D::Error> {
        <u64 as serde::Deserialize>::deserialize(d).map(std::time::Duration::from_secs)
    }
}
pub fn describe_queued(v: Queued) -> String {
    match v.job { Job::Idle => "idle".into(), Job::Run { max_wait, page_size } => format!("{} {page_size}", max_wait.as_millis()),
        Job::Batch { delays, grace } => format!("{delays:?} {grace:?}") }
}
pub fn describe_graced(v: Graced) -> String { format!("{} {}", v.grace.as_millis(), v.wait.as_millis()) }
pub fn describe_tagged(v: Tagged) -> String {
    match v.backend { Backend::Local => format!("local {}", v.retries), Backend::Remote(e) => format!("remote {} {}", e.base_url, v.retries) }
}
pub fn describe_flat(v: Flat) -> String { format!("{} {}", v.extra.max_depth, v.retries) }
pub fn describe_keyed(v: Keyed) -> String {
    let mut parts: Vec<String> = v.labels.iter().map(|(k, x)| format!("label {k}={x}")).collect();
    parts.extend(v.profiles.iter().map(|(k, x)| format!("profile {k}={}", x.max_chars)));
    parts.sort();
    parts.join(", ")
}
pub fn describe_adjacent(v: Adjacent) -> String {
    match v.size { Size::Auto => "auto".into(), Size::Fixed(c) => format!("fixed {}", c.max_chars) }
}
pub fn describe_timed(v: Timed) -> String {
    let step = v.step.map(|d| d.as_millis());
    format!("{} {} {step:?}", v.wait.as_millis(), v.limit.as_millis())
}
"#;

const WIRE_PROBE: &str = r#"
$failures = [];
function same(string $class, string $json, string $expected): void {
    global $failures;
    $from = "Fixture\\$class::from_json";
    $describe = "Fixture\\FixtureApi::describe$class";
    try {
        $actual = $describe($from($json));
    } catch (Exception $e) {
        $failures[] = "$class $json: " . $e->getMessage();
        return;
    }
    if ($actual !== $expected) {
        $failures[] = "$class $json: '$actual', expected '$expected'";
    }
}
same('Tagged', '{"backend":{"type":"remote","baseUrl":"u"},"retries":2}', 'remote u 2');
same('Flat', '{"maxDepth":3,"retries":2}', '3 2');
same('Keyed', '{"labels":{"maxChars":"x"},"a":{"max_chars":4}}', 'label maxChars=x, profile a=4');
same('Adjacent', '{"size":{"kind":"fixed","value":{"maxChars":5}}}', 'fixed 5');
same('Queued', '{"job":{"type":"run","maxWait":5,"pageSize":3}}', '5 3');
same('Queued', '{"job":{"type":"batch","delays":[2],"grace":4}}', '[2ms] Some(4ms)');
same('Graced', '{"grace":7,"wait":5}', '7000 5');
same('Timed', '{}', '0 1500 None');
same('Timed', '{"wait":2500,"limit":{"secs":1,"nanos":0},"step":5}', '2500 1000 Some(5)');
if ($failures) { echo implode("\n", $failures), "\n"; exit(1); }
echo "omitted keys passed\n";
"#;

const DURATIONS_CORE: &str = r#"
use std::time::Duration;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Schedule {
    #[serde(default)] pub delays: Vec<Duration>,
    #[serde(default)] pub maybe: Option<Vec<Duration>>,
    #[serde(default)] pub named: std::collections::HashMap<String, Duration>,
}
impl Schedule {
    pub fn total(&self) -> u64 {
        let all = self.delays.iter().chain(self.maybe.iter().flatten()).chain(self.named.values());
        all.map(|d| d.as_millis() as u64).sum()
    }
}
pub fn describe_schedule(v: Schedule) -> String {
    let millis = |list: &[Duration]| list.iter().map(|d| d.as_millis().to_string()).collect::<Vec<_>>().join(",");
    let named: Vec<String> = v.named.iter().map(|(k, d)| format!("{k}={}", d.as_millis())).collect();
    format!("{} {:?} {}", millis(&v.delays), v.maybe.as_deref().map(millis), named.join(","))
}
fn total(list: &[Duration]) -> u64 { list.iter().map(|d| d.as_millis() as u64).sum() }
pub fn total_owned(delays: Vec<Duration>) -> u64 { total(&delays) }
pub fn total_borrowed(delays: &[Duration]) -> u64 { total(delays) }
pub fn total_optional(delays: Option<Vec<Duration>>) -> u64 { delays.map_or(0, |d| total(&d)) }
pub fn total_named(delays: std::collections::HashMap<String, Duration>) -> u64 {
    delays.values().map(|d| d.as_millis() as u64).sum()
}
pub fn backoff(steps: u32) -> Vec<Duration> { (1..=steps).map(|s| Duration::from_millis(u64::from(s) * 10)).collect() }
pub fn maybe_backoff(steps: u32) -> Option<Vec<Duration>> { (steps > 0).then(|| backoff(steps)) }
pub fn named_backoff() -> std::collections::HashMap<String, Duration> {
    [("a".to_string(), Duration::from_secs(1))].into_iter().collect()
}
"#;

const DURATIONS_PROBE: &str = r#"
$value = Fixture\Schedule::from_json('{"delays":[5,{"secs":1,"nanos":0}],"maybe":[7],"named":{"a":3}}');
$actual = Fixture\FixtureApi::describeSchedule($value);
if ($actual !== '5,1000 Some("7") a=3') { echo $actual, "\n"; exit(1); }
if ($value->total() !== 1015) { echo $value->total(), "\n"; exit(1); }
$api = Fixture\FixtureApi::class;
$got = [
    $api::totalOwned([1, 2]), $api::totalBorrowed([3, 4]), $api::totalOptional([5]), $api::totalOptional(),
    $api::totalNamed(['a' => 6]), $api::backoff(2), $api::maybeBackoff(1), $api::maybeBackoff(0),
    $api::namedBackoff(),
];
if ($got !== [3, 7, 5, 0, 6, [10, 20], [10], null, ['a' => 1000]]) { var_export($got); exit(1); }
try { $api::totalOwned([-1]); echo "negative accepted\n"; exit(1); } catch (Exception $e) {}
echo "omitted keys passed\n";
"#;

const DURATION_KEYS_CORE: &str = r#"
use ahash::AHashMap;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;
fn weighed<'a>(entries: impl Iterator<Item = (u64, &'a Duration)>) -> u64 {
    entries.map(|(key, wait)| key * wait.as_millis() as u64).sum()
}
pub fn total_cow(delays: AHashMap<Cow<'static, str>, Duration>) -> u64 {
    weighed(delays.iter().map(|(k, d)| (k.len() as u64, d)))
}
pub fn total_counted(delays: HashMap<u64, Duration>) -> u64 { weighed(delays.iter().map(|(k, d)| (*k, d))) }
pub fn total_sized(delays: Option<HashMap<usize, Duration>>) -> u64 {
    delays.map_or(0, |delays| weighed(delays.iter().map(|(k, d)| (*k as u64, d))))
}
pub fn total_ordered(delays: &BTreeMap<u64, Duration>) -> u64 { weighed(delays.iter().map(|(k, d)| (*k, d))) }
pub fn counted_backoff() -> HashMap<u64, Duration> { [(4, Duration::from_millis(5))].into_iter().collect() }
pub fn sized_backoff(on: bool) -> Option<HashMap<usize, Duration>> {
    on.then(|| [(6, Duration::from_secs(1))].into_iter().collect())
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Ledger {
    #[serde(default)] pub counted: HashMap<u64, Duration>,
}
impl Ledger {
    pub fn total(&self) -> u64 { weighed(self.counted.iter().map(|(k, d)| (*k, d))) }
}
pub fn total_ledger(ledger: Ledger) -> u64 { ledger.total() }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
pub enum Plan { #[default] Idle, Timed { waits: HashMap<u64, Duration> } }
pub fn total_plan(plan: Plan) -> u64 {
    match plan { Plan::Idle => 0, Plan::Timed { waits } => weighed(waits.iter().map(|(k, d)| (*k, d))) }
}
"#;

const DURATION_KEYS_PROBE: &str = r#"
$api = Fixture\FixtureApi::class;
$got = [
    $api::totalCow(['ab' => 3]), $api::totalCounted([2 => 3, 4 => 5]), $api::totalSized([7 => 2]),
    $api::totalSized(), $api::totalOrdered([3 => 3]), $api::countedBackoff(), $api::sizedBackoff(true),
    $api::sizedBackoff(false),
];
if ($got !== [6, 26, 14, 0, 9, [4 => 5], [6 => 1000], null]) { var_export($got); exit(1); }
$ledger = Fixture\Ledger::from_json('{"counted":{"2":3}}');
if ([$ledger->total(), $api::totalLedger($ledger)] !== [6, 6]) { echo $ledger->total(), "\n"; exit(1); }
$plan = Fixture\Plan::timed([2 => 4]);
if ($api::totalPlan($plan) !== 8) { echo $api::totalPlan($plan), "\n"; exit(1); }
foreach (['totalCounted', 'totalSized', 'totalOrdered'] as $method) {
    try { $api::$method([-1 => 3]); echo "$method accepted a negative key\n"; exit(1); } catch (Exception $e) {}
}
echo "omitted keys passed\n";
"#;

const INTEGER_MAPS_CORE: &str = r#"
use std::collections::{BTreeMap, HashMap};
fn weighed(counts: &HashMap<u64, u32>) -> u64 { counts.iter().map(|(k, v)| k * u64::from(*v)).sum() }
pub fn plain_keys(counts: HashMap<u64, u32>) -> u64 { weighed(&counts) }
pub fn plain_borrowed(counts: &HashMap<u64, u32>) -> u64 { weighed(counts) }
pub fn plain_sized(names: Option<HashMap<usize, String>>) -> u64 {
    names.map_or(0, |names| names.iter().map(|(k, v)| (*k * v.len()) as u64).sum())
}
pub fn plain_ordered(counts: &BTreeMap<u64, u64>) -> u64 { counts.iter().map(|(k, v)| k * v).sum() }
pub fn plain_values(totals: HashMap<String, u64>) -> u64 { totals.values().sum() }
pub fn plain_nested(rows: Vec<HashMap<u64, u32>>) -> u64 { rows.iter().map(weighed).sum() }
pub fn plain_back() -> HashMap<u64, u32> { [(2, 3)].into_iter().collect() }
pub fn small_keys(counts: HashMap<u32, i32>) -> i64 { counts.iter().map(|(k, v)| i64::from(*k) * i64::from(*v)).sum() }
pub fn small_back() -> HashMap<u8, String> { [(9, "x".to_string())].into_iter().collect() }
pub fn tallies(rows: HashMap<u32, Tally>) -> u64 { rows.iter().map(|(k, v)| u64::from(*k) * v.total()).sum() }
pub fn tallies_back() -> HashMap<u64, Tally> { [(3, Tally::default())].into_iter().collect() }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Level { #[default] Low, High }
pub fn levels(rows: HashMap<u64, Level>) -> u64 {
    rows.iter().map(|(k, v)| if matches!(v, Level::High) { *k } else { 0 }).sum()
}
pub fn values_back() -> Option<HashMap<u32, usize>> { Some([(4, 5)].into_iter().collect()) }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Tally {
    #[serde(default)] pub counts: HashMap<u64, u32>,
    #[serde(default)] pub totals: HashMap<u32, u64>,
}
impl Tally {
    pub fn total(&self) -> u64 { weighed(&self.counts) + self.totals.values().sum::<u64>() }
}
pub fn total_tally(tally: Tally) -> u64 { tally.total() }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
pub enum Count { #[default] Idle, Of { counts: HashMap<u64, u32> } }
pub fn total_count(count: Count) -> u64 {
    match count { Count::Idle => 0, Count::Of { counts } => weighed(&counts) }
}
"#;

const INTEGER_MAPS_PROBE: &str = r#"
$api = Fixture\FixtureApi::class;
$got = [
    $api::plainKeys([2 => 3]), $api::plainBorrowed([4 => 5]), $api::plainSized([3 => 'ab']), $api::plainSized(),
    $api::plainOrdered([2 => 7]), $api::plainValues(['a' => 8]), $api::plainNested([[1 => 2], [3 => 4]]),
    $api::plainBack(), $api::valuesBack(), $api::smallKeys([2 => -3]), $api::smallBack(),
];
if ($got !== [6, 20, 6, 0, 14, 8, 14, [2 => 3], [4 => 5], -6, [9 => 'x']]) { var_export($got); exit(1); }
$tally = Fixture\Tally::from_json('{"counts":{"2":3},"totals":{"4":5}}');
$count = Fixture\Count::of([6 => 7]);
$got = [$tally->total(), $api::totalTally($tally), $tally->counts, $tally->totals, $api::totalCount($count)];
if ($got !== [11, 11, [2 => 3], [4 => 5], 42]) { var_export($got); exit(1); }
if ($api::tallies([2 => $tally]) !== 22 || array_keys($api::talliesBack()) !== [3]) { echo "struct values\\n"; exit(1); }
if ($api::levels([5 => 'High', 6 => 'Low']) !== 5) { echo "enum values\\n"; exit(1); }
foreach ([['plainKeys', [-1 => 3]], ['plainValues', ['a' => -1]], ['levels', [-1 => 'Low']]] as [$method, $argument]) {
    try { $api::$method($argument); echo "$method accepted a negative number\n"; exit(1); } catch (Exception $e) {}
}
echo "omitted keys passed\n";
"#;

const CHECKED_MAPS_CORE: &str = r#"
use std::collections::HashMap;
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Level { #[default] Low, High }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Ranked {
    #[serde(default)] pub narrow: HashMap<u32, Level>,
    #[serde(default)] pub wide: HashMap<u64, Level>,
    #[serde(default)] pub ranks: HashMap<Level, u64>,
}
impl Ranked {
    pub fn total(&self) -> u64 {
        self.narrow.keys().map(|k| u64::from(*k)).sum::<u64>() + self.wide.keys().sum::<u64>()
            + self.ranks.values().sum::<u64>()
    }
}
pub fn total_ranked(ranked: Ranked) -> u64 { ranked.total() }
pub fn ranked_levels(rows: HashMap<u32, Level>) -> u64 { rows.keys().map(|k| u64::from(*k)).sum() }
pub fn levels_back() -> HashMap<u32, Level> { [(7, Level::High)].into_iter().collect() }
pub fn ranks_sum(ranks: HashMap<Level, u64>) -> u64 { ranks.values().sum() }
pub fn ranks_back() -> HashMap<Level, u64> { [(Level::Low, 8)].into_iter().collect() }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Attached {
    #[serde(default)] pub docs: HashMap<u64, serde_json::Value>,
    #[serde(default)] pub blobs: HashMap<u32, Vec<u8>>,
}
impl Attached {
    pub fn total(&self) -> u64 {
        self.docs.keys().sum::<u64>() + self.blobs.keys().map(|k| u64::from(*k)).sum::<u64>()
    }
}
pub fn total_attached(attached: Attached) -> u64 { attached.total() }
pub fn blobs_sum(blobs: HashMap<u32, Vec<u8>>) -> u64 { blobs.iter().map(|(k, v)| u64::from(*k) * v.len() as u64).sum() }
pub fn blobs_back() -> HashMap<u32, Vec<u8>> { [(10, vec![1])].into_iter().collect() }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Huge { #[serde(default)] pub counts: HashMap<u64, u32> }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
pub enum Packed {
    #[default] Idle,
    Blobs { blobs: HashMap<u32, Vec<u8>> },
    Ranks { ranks: HashMap<u64, Level> },
}
pub fn total_packed(packed: Packed) -> u64 {
    match packed {
        Packed::Idle => 0,
        Packed::Blobs { blobs } => blobs_sum(blobs),
        Packed::Ranks { ranks } => ranks.keys().sum(),
    }
}
pub fn maybe_blobs(blobs: Option<&HashMap<u32, Vec<u8>>>) -> u64 { blobs.map_or(0, |blobs| blobs.keys().map(|k| u64::from(*k)).sum()) }
pub fn huge_keys() -> Huge { Huge { counts: [(u64::MAX, 1)].into_iter().collect() } }
pub fn huge_values() -> HashMap<String, u64> { [("a".to_string(), u64::MAX)].into_iter().collect() }
pub fn huge_ranks() -> HashMap<Level, u64> { [(Level::Low, u64::MAX)].into_iter().collect() }
"#;

const CHECKED_MAPS_PROBE: &str = r#"
$api = Fixture\FixtureApi::class;
$ranked = Fixture\Ranked::from_json('{"narrow":{"1":"High"},"wide":{"2":"Low"},"ranks":{"High":3}}');
$got = [
    $ranked->total(), $api::totalRanked($ranked), $ranked->narrow, $ranked->wide, $ranked->ranks,
    $api::rankedLevels([4 => 'Low']), $api::levelsBack(), $api::ranksSum(['Low' => 5]), $api::ranksBack(),
];
$want = [6, 6, [1 => 'High'], [2 => 'Low'], ['High' => 3], 4, [7 => 'High'], 5, ['Low' => 8]];
if ($got !== $want) { var_export($got); exit(1); }
$attached = Fixture\Attached::from_json('{"docs":{"2":true},"blobs":{"3":[4]}}');
$got = [
    $attached->total(), $api::totalAttached($attached), array_keys($attached->blobs),
    $api::blobsSum([12 => [1, 2]]), array_keys($api::blobsBack()),
];
if ($got !== [5, 5, [3], 24, [10]]) { var_export($got); exit(1); }
$got = [
    $api::totalPacked(Fixture\Packed::blobs([13 => [1]])), $api::totalPacked(Fixture\Packed::ranks([14 => 'Low'])),
    $api::maybeBlobs([15 => [1]]), $api::maybeBlobs(),
];
if ($got !== [13, 14, 15, 0]) { var_export($got); exit(1); }
$refused = [
    fn () => $api::rankedLevels([-1 => 'Low']),
    fn () => $api::rankedLevels([4294967296 => 'Low']),
    fn () => $api::ranksSum(['Low' => -1]),
    fn () => $api::blobsSum([4294967296 => [1]]),
    fn () => $api::hugeKeys(),
    fn () => $api::hugeValues(),
    fn () => $api::hugeRanks(),
];
foreach ($refused as $number => $call) {
    try { $call(); echo "call $number accepted a number out of range\n"; exit(1); } catch (Exception $e) {}
}
echo "omitted keys passed\n";
"#;

const JSON_RECEIVER_CORE: &str = r#"
use std::collections::{BTreeMap, HashMap};
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Noted {
    #[serde(default)] pub notes: HashMap<String, serde_json::Value>,
    #[serde(default)] pub ordered: BTreeMap<String, serde_json::Value>,
    #[serde(default)] pub extra: Option<HashMap<String, serde_json::Value>>,
    #[serde(default)] pub numbered: HashMap<u64, serde_json::Value>,
    #[serde(default)] pub doc: serde_json::Value,
}
impl Noted {
    pub fn described(&self) -> String {
        let extra = self.extra.as_ref().map(|extra| extra.iter().collect::<BTreeMap<_, _>>());
        let notes: BTreeMap<_, _> = self.notes.iter().collect();
        let numbered: BTreeMap<_, _> = self.numbered.iter().collect();
        serde_json::to_string(&(notes, &self.ordered, extra, numbered, &self.doc)).unwrap()
    }
}
"#;

const JSON_RECEIVER_PROBE: &str = r#"
$noted = Fixture\Noted::from_json('{"notes":{"a":1},"ordered":{"b":[2]},"extra":{"c":true},"numbered":{"3":"x"},"doc":{"d":null}}');
$want = '[{"a":1},{"b":[2]},{"c":true},{"3":"x"},{"d":null}]';
if ($noted->described() !== $want) { echo $noted->described(); exit(1); }
echo "omitted keys passed\n";
"#;

const JSON_MAPS_CORE: &str = r#"
use std::collections::{BTreeMap, HashMap};
fn described<K: Ord + serde::Serialize>(map: impl IntoIterator<Item = (K, serde_json::Value)>) -> String {
    serde_json::to_string(&map.into_iter().collect::<BTreeMap<_, _>>()).unwrap()
}
pub fn named_notes(notes: HashMap<String, serde_json::Value>) -> String { described(notes) }
pub fn borrowed_notes(notes: &BTreeMap<String, serde_json::Value>) -> String { described(notes.clone()) }
pub fn optional_notes(notes: Option<HashMap<String, serde_json::Value>>) -> String { notes.map_or_else(String::new, described) }
pub fn numbered_notes(notes: HashMap<u64, serde_json::Value>) -> String { described(notes) }
pub fn optional_numbered(notes: Option<&HashMap<u32, serde_json::Value>>) -> String {
    notes.map_or_else(String::new, |notes| described(notes.clone()))
}
pub fn named_back() -> HashMap<String, serde_json::Value> { [("a".to_string(), serde_json::json!([1]))].into_iter().collect() }
pub fn ordered_back() -> BTreeMap<String, serde_json::Value> { named_back().into_iter().collect() }
pub fn numbered_back() -> HashMap<u64, serde_json::Value> { [(2, serde_json::json!("x"))].into_iter().collect() }
pub fn optional_back() -> Option<HashMap<u32, serde_json::Value>> { Some([(3, serde_json::Value::Null)].into_iter().collect()) }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf { #[serde(default)] pub label: String }
impl Shelf {
    pub fn notes(&self) -> HashMap<String, serde_json::Value> { [(self.label.clone(), serde_json::json!({"n": 1}))].into_iter().collect() }
}
"#;

const JSON_MAPS_PROBE: &str = r#"
$api = Fixture\FixtureApi::class;
$shelf = Fixture\Shelf::from_json('{"label":"s"}');
$got = [
    $api::namedNotes(['a' => '1']), $api::borrowedNotes(['b' => '[2]']), $api::optionalNotes(['c' => 'true']),
    $api::optionalNotes(), $api::numberedNotes([4 => '{"d":null}']), $api::optionalNumbered([5 => '6']),
    $api::namedBack(), $api::orderedBack(), $api::numberedBack(), $api::optionalBack(),
    $shelf->notes(),
];
$want = [
    // Each entry of a parameter is a JSON string in the core; each returned entry is its JSON text. ~keep
    '{"a":"1"}', '{"b":"[2]"}', '{"c":"true"}', '', '{"4":"{\\"d\\":null}"}', '{"5":"6"}',
    ['a' => '[1]'], ['a' => '[1]'], [2 => '"x"'], [3 => 'null'], ['s' => '{"n":1}'],
];
if ($got !== $want) { var_export($got); exit(1); }
echo "omitted keys passed\n";
"#;

const OPTIONAL_MAPS_CORE: &str = r#"
use std::collections::HashMap;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Parcel {
    #[serde(default)] pub blobs: Option<HashMap<u32, Vec<u8>>>,
    #[serde(default)] pub docs: Option<HashMap<u64, serde_json::Value>>,
}
impl Parcel {
    pub fn total(&self) -> u64 {
        self.blobs.iter().flatten().map(|(k, _)| u64::from(*k)).sum::<u64>()
            + self.docs.iter().flatten().map(|(k, _)| k).sum::<u64>()
    }
}
pub fn total_parcel(parcel: Parcel) -> u64 { parcel.total() }
"#;

const OPTIONAL_MAPS_PROBE: &str = r#"
$parcel = Fixture\Parcel::from_json('{"blobs":{"3":[4]},"docs":{"2":true}}');
$empty = Fixture\Parcel::from_json('{}');
$api = Fixture\FixtureApi::class;
$got = [$parcel->total(), $api::totalParcel($parcel), $empty->total(), $api::totalParcel($empty)];
if ($got !== [5, 5, 0, 0]) { var_export($got); exit(1); }
echo "omitted keys passed\n";
"#;

const HUGE_JSON_CORE: &str = r#"
use std::collections::HashMap;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Stock { #[serde(default)] pub counts: HashMap<u64, u32> }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
pub enum Shipment { #[default] Idle, Of { counts: HashMap<u64, u32> } }
pub fn stock_total(stock: Stock) -> u64 { stock.counts.keys().sum() }
pub fn shipment_total(shipment: Shipment) -> u64 {
    match shipment { Shipment::Idle => 0, Shipment::Of { counts } => counts.keys().sum() }
}
"#;

const HUGE_JSON_PROBE: &str = r#"
$refused = [
    fn () => Fixture\Stock::from_json('{"counts":{"18446744073709551615":1}}'),
    fn () => Fixture\Shipment::from_json('{"kind":"Of","counts":{"18446744073709551615":1}}'),
];
foreach ($refused as $number => $call) {
    try { $call(); echo "call $number accepted a number out of range\n"; exit(1); } catch (Exception $e) {}
}
echo "omitted keys passed\n";
"#;

const JSON_NEWTYPES_CORE: &str = r#"
use std::collections::HashMap;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Schema(pub serde_json::Value);
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Index(pub HashMap<String, serde_json::Value>);
#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[cfg_attr(alef, alef(transparent_string(from = "from", into = "into_inner")))]
pub struct Id(String);
impl Id {
    pub fn from(value: String) -> Self { Self(value) }
    pub fn into_inner(self) -> String { self.0 }
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Form {
    #[serde(default)] pub schema: Schema,
    #[serde(default)] pub fallback: Option<Schema>,
    #[serde(default)] pub index: Index,
    #[serde(default)] pub extra: Option<Index>,
    #[serde(default)] pub by_id: HashMap<Id, serde_json::Value>,
    #[serde(default)] pub maybe_by_id: Option<HashMap<Id, serde_json::Value>>,
}
impl Form {
    pub fn described(&self) -> String {
        let fallback = self.fallback.as_ref().map(|schema| &schema.0);
        let extra = self.extra.as_ref().map(|index| &index.0);
        let by_id: std::collections::BTreeMap<_, _> = self.by_id.iter().map(|(id, value)| (&id.0, value)).collect();
        let maybe_by_id = self.maybe_by_id.iter().flatten().map(|(id, value)| (&id.0, value));
        let maybe_by_id: std::collections::BTreeMap<_, _> = maybe_by_id.collect();
        serde_json::to_string(&(&self.schema.0, fallback, &self.index.0, extra, by_id, maybe_by_id)).unwrap()
    }
}
"#;

const JSON_NEWTYPES_PROBE: &str = r#"
$form = Fixture\Form::from_json('{"schema":1,"fallback":2,"index":{"a":4},"extra":{"b":5},"by_id":{"c":6},"maybe_by_id":{"d":7}}');
if ($form->described() !== '[1,2,{"a":4},{"b":5},{"c":6},{"d":7}]') { echo $form->described(); exit(1); }
echo "omitted keys passed\n";
"#;

const ENUM_JSON_CORE: &str = r#"
use std::collections::{BTreeMap, HashMap};
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Level { #[default] Low, High }
fn described(map: impl IntoIterator<Item = (Level, serde_json::Value)>) -> String {
    serde_json::to_string(&map.into_iter().collect::<BTreeMap<_, _>>()).unwrap()
}
pub fn ranked_notes(notes: HashMap<Level, serde_json::Value>) -> String { described(notes) }
pub fn borrowed_ranks(notes: &BTreeMap<Level, serde_json::Value>) -> String { described(notes.clone()) }
pub fn optional_ranks(notes: Option<HashMap<Level, serde_json::Value>>) -> String { notes.map_or_else(String::new, described) }
pub fn ranks_back() -> HashMap<Level, serde_json::Value> { [(Level::High, serde_json::json!(2))].into_iter().collect() }
"#;

const ENUM_JSON_PROBE: &str = r#"
$api = Fixture\FixtureApi::class;
$got = [
    $api::rankedNotes(['High' => 'a']), $api::borrowedRanks(['Low' => 'b']), $api::optionalRanks(['Low' => 'c']),
    $api::optionalRanks(), $api::ranksBack(),
];
$want = ['{"High":"a"}', '{"Low":"b"}', '{"Low":"c"}', '', ['High' => '2']];
if ($got !== $want) { var_export($got); exit(1); }
try { $api::rankedNotes(['Middle' => 'a']); echo "accepted an unknown level\n"; exit(1); } catch (Exception $e) {}
echo "omitted keys passed\n";
"#;

const ONE_RENAMED_VARIANT_CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Sizing {
    #[default]
    Characters,
    Tokenizer { cache_dir: Option<String> },
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Chunking { pub sizing: Sizing }
pub fn describe_chunking(chunking: Chunking) -> String { serde_json::to_string(&chunking).unwrap() }
"#;

const ONE_RENAMED_VARIANT_PROBE: &str = r#"
$chunking = Fixture\Chunking::from_json('{"sizing":{"type":"tokenizer","cacheDir":"c"}}');
$got = Fixture\FixtureApi::describeChunking($chunking);
if ($got !== '{"sizing":{"type":"tokenizer","cache_dir":"c"}}') { echo $got; exit(1); }
echo "omitted keys passed\n";
"#;

const ENUM_CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Shape { #[default] Empty, Sized { width: u32 } }
pub fn width(shape: Shape) -> u32 { match shape { Shape::Empty => 1, Shape::Sized { width } => width } }
pub fn optional_width(shape: Option<Shape>) -> u32 { shape.map_or(0, width) }
"#;

const ENUM_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
$call = null;
foreach (get_declared_classes() as $class) {
    if (str_starts_with($class, 'Fixture\\') && method_exists($class, 'width')) { $call = $class; }
}
check($call !== null, 'facade class');
check($call::width('Empty') === 1, 'variant name');
check($call::width('{"Sized":{"width":7}}') === 7, 'JSON document');
foreach (['{"Sized":{"width":"seven"}}', 'garbage', ''] as $bad) {
    foreach (['width', 'optionalWidth'] as $method) {
        try {
            $call::$method($bad);
        } catch (Exception $error) {
            check(str_contains($error->getMessage(), 'invalid `shape`'), $error->getMessage());
            continue;
        }
        check(false, "$method accepted $bad");
    }
}
check($call::optionalWidth() === 0, 'omitted');
echo "enum arguments passed\n";
"#;

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_php_enum_arguments_whose_serde_impls_are_elsewhere() {
    let fixture = tempfile::tempdir().unwrap();
    let core = format!("{}\n{}", core_source(), DISTANT_SERDE_CORE);
    let generated = generate(fixture.path(), &core, true, "");
    let library = build_extension(
        fixture.path(),
        &format!(
            "{generated}\npub mod fixture {{ pub mod core {{ {} }} }}",
            core.replace("#[alef(legacy_constructor_fields = [\"url\"])]", "")
        ),
    );
    let output = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-r")
        .arg(DISTANT_SERDE_PROBE)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "distant serde passed\n");
}

const DISTANT_SERDE_CORE: &str = include_str!("fixtures/distant_serde/core.rs.txt");

const DISTANT_SERDE_PROBE: &str = r#"
function check(bool $ok, string $case): void { if (!$ok) { throw new Exception($case); } }
$api = Fixture\FixtureApi::class;
check($api::describe('named:x') === 'named:x', 'serde_with derives');
check($api::measure('7') === 7, 'impls in another module');
echo "distant serde passed\n";
"#;

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_reject_out_of_range_numbers_from_php_naming_the_field() {
    let fixture = tempfile::tempdir().unwrap();
    let core = format!("{}\n{}", core_source(), RANGE_CORE);
    let generated = generate(
        fixture.path(),
        &core,
        true,
        "[crates.php]\nconstructor_defaults = true\n",
    );
    let library = build_extension(
        fixture.path(),
        &format!(
            "{generated}\npub mod fixture {{ pub mod core {{ {} }} }}",
            core.replace("#[alef(legacy_constructor_fields = [\"url\"])]", "")
        ),
    );
    let output = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-r")
        .arg(RANGE_PROBE)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "17 range cases passed\n");
}

const RANGE_CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub max_bytes: u64,
    pub max_items: usize,
    pub max_depth: Option<u64>,
    pub shards: Vec<u64>,
    pub timeout: std::time::Duration,
    pub narrow: u32,
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Job { pub limits: Limits }
pub fn describe_limits(limits: Limits) -> String {
    format!(
        "{} {} {:?} {:?} {} {}",
        limits.max_bytes,
        limits.max_items,
        limits.max_depth,
        limits.shards,
        limits.timeout.as_millis(),
        limits.narrow
    )
}
pub fn describe_job(job: Job) -> String { describe_limits(job.limits) }
pub fn echo_count(count: u64) -> String { count.to_string() }
pub fn echo_narrow(narrow: u32) -> String { narrow.to_string() }
"#;

const RANGE_PROBE: &str = r#"
$checked = 0;
$failures = [];
function limits(array $changed = []): Fixture\Limits {
    return new Fixture\Limits(...array_merge(
        ['maxBytes' => 1, 'maxItems' => 2, 'maxDepth' => 3, 'shards' => [4], 'timeout' => 5, 'narrow' => 6],
        $changed,
    ));
}
function accepts(string $case, Closure $call, string $expected): void {
    global $checked, $failures;
    $checked++;
    try {
        $actual = $call();
        if ($actual !== $expected) { $failures[] = "$case: expected '$expected', got '$actual'"; }
    } catch (Throwable $e) {
        $failures[] = "$case: a valid value failed: {$e->getMessage()}";
    }
}
function rejects(string $case, Closure $call, string $expected): void {
    global $checked, $failures;
    $checked++;
    try {
        $actual = $call();
        $failures[] = "$case: accepted as " . var_export($actual, true);
    } catch (Throwable $e) {
        if (!str_contains($e->getMessage(), $expected)) { $failures[] = "$case: wrong failure: {$e->getMessage()}"; }
    }
}
function range_error(string $name, string $type): string { return "`$name` is outside the valid $type range"; }
$api = Fixture\FixtureApi::class;
$valid = '1 2 Some(3) [4] 5 6';
accepts('struct', fn() => $api::describeLimits(limits()), $valid);
accepts('nested struct', fn() => $api::describeJob(new Fixture\Job(limits: limits())), $valid);
accepts('zero', fn() => $api::echoCount(0), '0');
accepts('largest PHP integer', fn() => $api::echoCount(PHP_INT_MAX), (string) PHP_INT_MAX);
accepts('largest u32', fn() => $api::echoNarrow(4294967295), '4294967295');

rejects('u64 field', fn() => $api::describeLimits(limits(['maxBytes' => -1])), range_error('max_bytes', 'u64'));
rejects('usize field', fn() => $api::describeLimits(limits(['maxItems' => -1])), range_error('max_items', 'usize'));
rejects('optional field', fn() => $api::describeLimits(limits(['maxDepth' => -1])), range_error('max_depth', 'u64'));
rejects('list field', fn() => $api::describeLimits(limits(['shards' => [1, -1]])), range_error('shards', 'u64'));
rejects('duration field', fn() => $api::describeLimits(limits(['timeout' => -1])), range_error('timeout', 'u64'));
rejects('nested field', fn() => $api::describeJob(new Fixture\Job(limits: limits(['maxBytes' => -1]))), range_error('max_bytes', 'u64'));
rejects('u64 argument', fn() => $api::echoCount(-1), range_error('count', 'u64'));
// ext-php-rs itself refuses what a u32 cannot hold.
rejects('negative u32 field', fn() => limits(['narrow' => -1]), 'narrow');
rejects('large u32 field', fn() => limits(['narrow' => 4294967296]), 'narrow');
rejects('negative u32 argument', fn() => $api::echoNarrow(-1), 'narrow');
rejects('large u32 argument', fn() => $api::echoNarrow(4294967296), 'narrow');
// The process survived every rejection.
accepts('after rejections', fn() => $api::describeLimits(limits()), $valid);

if ($failures) { fwrite(STDOUT, implode("\n", $failures) . "\n"); exit(1); }
echo "$checked range cases passed\n";
"#;

fn run_constructor_probe(serde: bool) {
    let fixture = tempfile::tempdir().unwrap();
    let generated = generate(fixture.path(), core_source(), serde, "");
    let source = format!(
        "{generated}\npub mod fixture {{ pub mod core {{ {} }} }}",
        core_source().replace("#[alef(legacy_constructor_fields = [\"url\"])]", "")
    );
    let library = build_extension(fixture.path(), &source);
    let script = format!(
        "$serde = {serde};\n{}\n{}",
        php_probe(),
        if serde {
            ""
        } else {
            r#"try { new Fixture\RequiredResponse(); throw new Exception('missing complex guard'); } catch (Exception $e) { if (!str_contains($e->getMessage(), 'requires complex params')) { throw $e; } }"#
        }
    );
    let output = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-r")
        .arg(script)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "7 constructor cases passed\n");
}

#[test]
#[ignore = "requires PHP development headers and PHP"]
fn should_decode_through_the_core_type_beside_opaque_and_sanitized_fields() {
    let fixture = tempfile::tempdir().unwrap();
    let core = format!(
        "{}\n{}",
        core_source(),
        r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[alef(opaque)]
pub struct Token(String);
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Holding {
    #[serde(default)]
    pub retries: u32,
    #[serde(default)]
    pub token: Option<Token>,
    pub host: std::collections::VecDeque<u32>,
}
impl Default for Holding {
    fn default() -> Self {
        Self { retries: 3, token: None, host: std::collections::VecDeque::new() }
    }
}
"#
    );
    let generated = generate(fixture.path(), &core, true, "");
    assert!(
        generated.contains("impl<'de> serde::Deserialize<'de> for Holding"),
        "{generated}"
    );
    let library = build_extension(
        fixture.path(),
        &format!(
            "{generated}\npub mod fixture {{ pub mod core {{ {} }} }}",
            core.replace("#[alef(legacy_constructor_fields = [\"url\"])]", "")
                .replace("#[alef(opaque)]", "")
        ),
    );
    let output = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", library.display()))
        .arg("-r")
        .arg(
            r#"
// An omitted number is its type's zero, as in Rust, not the owner's default.
$value = Fixture\Holding::from_json('{"token":"t","host":[1,2]}');
if ($value->retries !== 0) { throw new Exception('retries ' . $value->retries); }
echo "core decoding passed\n";
"#,
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout), "core decoding passed\n");
}

fn generate(directory: &Path, core: &str, serde: bool, extra_config: &str) -> String {
    let source = directory.join("core.rs");
    std::fs::write(&source, core).unwrap();
    let mut api = alef::extract::extractor::extract(&[source.as_path()], "fixture", "1.0.0", None).unwrap();
    let response = api
        .types
        .iter_mut()
        .find(|typ| typ.name == "FalseDefaultResponse")
        .unwrap();
    response
        .fields
        .iter_mut()
        .find(|field| field.name == "retry_enabled")
        .unwrap()
        .typed_default = Some(DefaultValue::BoolLiteral(false));
    response
        .fields
        .iter_mut()
        .find(|field| field.name == "count")
        .unwrap()
        .typed_default = Some(DefaultValue::IntLiteral(0));
    // The CLI's sanitize pass and opaque detection, applied by hand to the fixture that needs them.
    for typ in &mut api.types {
        if typ.name == "Token" {
            typ.is_opaque = true;
        }
        if typ.name == "Holding" {
            let host = typ.fields.iter_mut().find(|field| field.name == "host").unwrap();
            host.sanitized = true;
            host.ty = alef::core::ir::TypeRef::String;
        }
    }
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages=[\"php\"]\n[[crates]]\nname=\"fixture\"\nsources=[\"core.rs\"]\n{extra_config}"
    ))
    .unwrap();
    let mut config = raw.resolve().unwrap().remove(0);
    let detector = directory.join("detector");
    std::fs::create_dir_all(detector.join("src")).unwrap();
    std::fs::write(
        detector.join("Cargo.toml"),
        if serde {
            "[dependencies]\nserde=\"1\"\nserde_json=\"1\"\n"
        } else {
            "[dependencies]\n"
        },
    )
    .unwrap();
    config.output_paths.insert("php".into(), detector.join("src"));
    let files = PhpBackend.generate_bindings(&api, &config).unwrap();
    let files: Vec<_> = files
        .iter()
        .filter(|file| file.path.file_name().is_some_and(|name| name == "lib.rs"))
        .collect();
    assert_eq!(files.len(), 1);
    files[0].content.clone()
}

fn build_extension(directory: &Path, source: &str) -> PathBuf {
    std::fs::create_dir_all(directory.join("src")).unwrap();
    std::fs::create_dir_all(directory.join(".cargo")).unwrap();
    std::fs::write(
        directory.join(".cargo/config.toml"),
        "[target.'cfg(target_os = \"macos\")']\nrustflags=[\"-C\",\"link-arg=-Wl,-undefined,dynamic_lookup\"]\n",
    )
    .unwrap();
    std::fs::write(directory.join("src/lib.rs"), source).unwrap();
    std::fs::write(directory.join("Cargo.toml"), {
        let mut manifest = CARGO_MANIFEST.replace("{ext_php_rs}", alef::core::template_versions::cargo::EXT_PHP_RS);
        // Only one fixture uses it, and CI denies the warning cargo gives for an unused one. ~keep
        if source.contains("feature = \"html\"") {
            manifest.push_str("[features]\ndefault = [\"html\"]\nhtml = []\n");
        }
        if source.contains("use ahash::") {
            manifest = manifest.replace("[dependencies]\n", "[dependencies]\nahash = \"0.8\"\n");
        }
        if source.contains("serde_with::") {
            manifest = manifest.replace("[dependencies]\n", "[dependencies]\nserde_with = \"3\"\n");
        }
        manifest
    })
    .unwrap();
    std::fs::write(
        directory.join("mise.toml"),
        // Not `--offline`: a clean CI runner has not fetched ext-php-rs. ~keep
        "[tasks.build]\nrun = \"cargo build\"\n",
    )
    .unwrap();
    let target = std::env::var_os("ALEF_PHP_NATIVE_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| directory.join("target"));
    let output = mise_task::mise_run(directory, "build")
        .env("CARGO_TARGET_DIR", &target)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    target.join("debug").join(format!(
        "{}alef_php_constructor_probe{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ))
}

const CARGO_MANIFEST: &str = r#"[package]
name = "alef-php-constructor-probe"
version = "0.0.0"
edition = "2024"
[lib]
crate-type = ["cdylib"]
[dependencies]
ext-php-rs = "={ext_php_rs}"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
"#;

fn core_source() -> &'static str {
    r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct BlockDetails { pub vendor: String }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct LegacyResponse { pub url: String }
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[alef(legacy_constructor_fields = ["url"])]
pub struct Response {
    pub url: String,
    #[serde(default)] pub block_details: Option<BlockDetails>,
    #[serde(default)] pub retry_enabled: Option<bool>,
    #[serde(default)] pub enforce: bool,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[alef(legacy_constructor_fields = ["url"])]
pub struct FalseDefaultResponse { pub url: String, pub retry_enabled: Option<bool>, pub count: Option<u32> }
impl Default for FalseDefaultResponse {
    fn default() -> Self { Self { url: String::new(), retry_enabled: Some(false), count: Some(0) } }
}
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct RequiredResponse { pub url: String, pub block_details: BlockDetails }
"#
}

fn php_probe() -> &'static str {
    r#"
$legacy = new Fixture\LegacyResponse('legacy');
if ($legacy->url !== 'legacy') { throw new Exception('legacy URL changed'); }
foreach ([['omitted', null], ['null', null], ['false', false], ['true', true]] as [$url, $retry]) {
    $args = [$url];
    if ($url !== 'omitted') {
        if ($serde) { $args[] = null; }
        $args[] = $retry;
        $args[] = $retry === true;
    }
    $response = new Fixture\Response(...$args);
    if ($response->url !== $url || $response->getBlockDetails() !== null
        || $response->retryEnabled !== $retry || $response->enforce !== ($retry === true)) {
        throw new Exception('optional constructor values changed');
    }
}
foreach ([new Fixture\FalseDefaultResponse('default'), new Fixture\FalseDefaultResponse('explicit', false, 0)] as $default) {
    if ($default->retryEnabled !== false || $default->count !== 0) {
        throw new Exception('Some(false)/Some(0) default changed');
    }
}
echo "7 constructor cases passed\n";
"#
}
