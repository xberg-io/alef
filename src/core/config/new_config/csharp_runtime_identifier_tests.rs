use super::NewAlefConfig;

fn resolve(workspace: &str, krate: &str) -> Result<(), String> {
    let config = format!(
        "[workspace]\nlanguages = [\"ffi\", \"csharp\"]\n{workspace}\n\
         [[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n{krate}\n"
    );
    let parsed: NewAlefConfig = toml::from_str(&config).expect("config parses");
    parsed.resolve().map(drop).map_err(|error| error.to_string())
}

#[test]
fn an_unknown_identifier_in_the_workspace_table_is_rejected() {
    let error = resolve("[workspace.csharp]\nruntime_identifiers = [\"win-x86\"]\n", "").expect_err("unknown RID");
    assert!(error.contains("`win-x86`"), "{error}");
}

#[test]
fn a_list_that_leaves_nothing_to_ship_is_rejected() {
    for krate in [
        "[crates.csharp]\nruntime_identifiers = []\n",
        "[crates.targets]\nwindows_x64 = false\n[crates.csharp]\nruntime_identifiers = [\"win-x64\"]\n",
    ] {
        let error = resolve("", krate).expect_err("nothing to ship");
        assert!(error.contains("no runtime identifier"), "{krate}: {error}");
    }
}
