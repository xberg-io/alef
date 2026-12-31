//! A method that takes or returns a newtype list no binding can express is rejected, with the
//! crate-wide exclude that removes it.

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

fn generate(exclude: &str) -> anyhow::Result<()> {
    let directory = tempfile::tempdir()?;
    std::fs::write(directory.path().join("lib.rs"), CORE)?;
    let config_path = directory.path().join("alef.toml");
    let toml = format!(
        "[workspace]\nlanguages = [\"python\"]\n[[crates]]\nname = \"sample-core\"\nsources = [\"{}\"]\n{exclude}\n",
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
fn should_name_the_crate_wide_exclude_for_each_rejected_method() {
    let error = format!("{:#}", generate("").expect_err("the binding would not compile"));
    for method in ["fill", "fill_maybe", "labels"] {
        let remedy = format!("`[crates.exclude] methods = [\"Client.{method}\"]`");
        assert!(error.contains(&remedy), "missing {remedy}: {error}");
    }
}

#[test]
fn should_generate_once_the_named_methods_are_excluded_crate_wide() {
    generate("[crates.exclude]\nmethods = [\"Client.fill\", \"Client.fill_maybe\", \"Client.labels\"]")
        .expect("the excluded methods are not validated");
}
