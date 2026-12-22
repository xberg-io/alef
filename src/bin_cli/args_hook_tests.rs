//! The shipped pre-commit hook entries must only use arguments the CLI accepts.

use super::*;

#[derive(serde::Deserialize)]
struct Hook {
    id: String,
    entry: String,
}

#[test]
fn shipped_pre_commit_hooks_only_use_accepted_cli_arguments() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/.pre-commit-hooks.yaml");
    let raw = std::fs::read_to_string(path).expect("read .pre-commit-hooks.yaml");
    let hooks: Vec<Hook> = serde_saphyr::from_str(&raw).expect("parse .pre-commit-hooks.yaml");
    assert!(!hooks.is_empty(), "no hooks parsed from {path}");

    for hook in &hooks {
        let mut words = hook.entry.split_whitespace();
        let launcher = words.next().expect("hook entry has a launcher");
        assert_eq!(
            launcher, "hooks/alef_hook.py",
            "hook {} uses an unknown launcher",
            hook.id
        );
        let mut argv = vec!["alef"];
        argv.extend(words);
        assert!(argv.len() > 1, "hook {} forwards no subcommand to the CLI", hook.id);
        if let Err(err) = Cli::try_parse_from(&argv) {
            panic!("hook {} entry `{}` is rejected by the CLI: {err}", hook.id, hook.entry);
        }
    }
}
