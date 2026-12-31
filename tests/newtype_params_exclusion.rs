//! A method that no binding emits may take or return a newtype list no binding can express.

use alef::core::config::NewAlefConfig;

const CORE: &str = "pub struct Label(pub String);
pub struct Client { labels: Vec<Label> }
impl Client {
    pub fn fill(&self, labels: &mut Vec<Label>) {}
    pub fn fill_maybe(&self, labels: Option<&mut Vec<Label>>) {}
    pub fn labels(&self) -> &[Label] { &self.labels }
    pub fn keep(&self) -> u32 { 0 }
}
";

fn generate(language: &str, section: &str) -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    std::fs::write(directory.path().join("lib.rs"), CORE)?;
    let config_path = directory.path().join("alef.toml");
    let toml = format!(
        "[workspace]\nlanguages = [\"{language}\"]\n[[crates]]\nname = \"sample-core\"\nsources = [\"{}\"]\n\
         {section}\n",
        directory.path().join("lib.rs").display()
    );
    std::fs::write(&config_path, &toml)?;
    let raw: NewAlefConfig = toml::from_str(&toml)?;
    let mut config = raw.resolve()?.remove(0);
    config.workspace_root = Some(directory.path().to_path_buf());
    let api = alef::cli::pipeline::extract(&config, &config_path, true)?;
    alef::cli::pipeline::generate(&api, &config, &config.languages, true, &config_path, false)?;
    Ok(())
}

#[test]
fn should_reject_the_method_when_the_language_does_not_exclude_it() {
    let error = generate("elixir", "").expect_err("the binding would not compile");
    assert!(
        format!("{error:#}").contains("mutable transparent-wrapper parameter"),
        "{error:#}"
    );
}

#[test]
fn should_accept_the_method_when_the_language_excludes_it_by_name() {
    for language in ["elixir", "kotlin_android"] {
        generate(
            language,
            &format!("[crates.{language}]\nexclude_functions = [\"fill\", \"fill_maybe\", \"labels\"]"),
        )
        .unwrap_or_else(|error| panic!("{language}: {error:#}"));
    }
}

#[test]
fn should_accept_the_method_when_the_language_excludes_its_type() {
    for language in ["python", "node", "ruby", "wasm"] {
        generate(language, &format!("[crates.{language}]\nexclude_types = [\"Client\"]"))
            .unwrap_or_else(|error| panic!("{language}: {error:#}"));
    }
}
