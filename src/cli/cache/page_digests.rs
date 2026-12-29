//! What a run without `poly` knows about a Markdown page `poly` formatted (alef#1287).
//!
//! alef cannot reproduce `poly`'s bytes, so the `[pages]` table of the generation record ties each
//! page to its render: `<digest of the render>:<alef:hash: of the file written from it>`. A writer
//! notes the digest, and `finalize_hashes` seals the stamp once every formatter has run. The digest
//! also covers the `sync.text_replacements` rules, which rewrite pages after they are written.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::generation_record::{GENERATION_RECORD, recorded_pages, root_key, update_pages};
use crate::core::config::SyncConfig;
use crate::core::hash;

/// The `sync.text_replacements` of the config each working directory's run loaded, as text.
static REPLACEMENT_RULES: Mutex<BTreeMap<PathBuf, String>> = Mutex::new(BTreeMap::new());

/// Tell the writers under `base_dir` which replacement rules apply. Called by the config loader,
/// so that the rules are those of the config in use, `--config` included.
pub(crate) fn use_replacement_rules(base_dir: &Path, sync: Option<&SyncConfig>) -> anyhow::Result<()> {
    let text = match sync {
        Some(sync) if !sync.text_replacements.is_empty() => serde_json::to_string(&sync.text_replacements)?,
        _ => String::new(),
    };
    let mut rules = REPLACEMENT_RULES.lock().unwrap_or_else(|error| error.into_inner());
    rules.insert(root_key(base_dir), text);
    Ok(())
}

fn replacement_rules(base_dir: &Path) -> String {
    let rules = REPLACEMENT_RULES.lock().unwrap_or_else(|error| error.into_inner());
    rules.get(&root_key(base_dir)).cloned().unwrap_or_default()
}

fn digest(rules: &str, rendered: &str) -> String {
    hash::hash_content(&format!("{rules}\0{}", hash::strip_hash_line(rendered)))
}

/// The stamp of a file that is unedited since alef stamped it.
fn intact_stamp(content: &str) -> Option<String> {
    hash::extract_hash(content).filter(|stamp| *stamp == hash::compute_file_hash(content))
}

/// Whether `rendered` is a generated Markdown page, whose final bytes depend on `poly`.
fn is_formatted_page(path: &Path, rendered: &str) -> bool {
    path.extension().is_some_and(|extension| extension == "md") && hash::content_has_alef_marker(rendered)
}

fn page_key(base_dir: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(base_dir).unwrap_or(path);
    relative.to_string_lossy().replace('\\', "/")
}

/// The recorded pages, read once by a run that judges many of them.
#[derive(Debug, Default)]
pub(crate) struct PageDigests {
    entries: BTreeMap<String, String>,
    rules: String,
}

impl PageDigests {
    /// What is recorded under `base_dir`, nothing when there is no readable record.
    pub(crate) fn read(base_dir: &Path) -> Self {
        Self {
            entries: recorded_pages(base_dir),
            rules: replacement_rules(base_dir),
        }
    }

    /// Whether the page at `path`, holding `existing`, was written from `rendered`. `Some(false)`
    /// when the render has changed. `None` when the record cannot say: it has no entry, or the
    /// render is the recorded one but the file is not the one written from it.
    pub(crate) fn matches(&self, base_dir: &Path, path: &Path, existing: &str, rendered: &str) -> Option<bool> {
        let entry = self.entries.get(&page_key(base_dir, path))?;
        let (recorded, stamp) = entry.split_once(':').unwrap_or((entry, ""));
        if recorded != digest(&self.rules, rendered) {
            return Some(false);
        }
        (intact_stamp(existing).as_deref() == Some(stamp)).then_some(true)
    }
}

/// Collects the pages one write delivers.
pub(crate) struct PageRecorder<'a> {
    base_dir: &'a Path,
    recorded: PageDigests,
    poly_available: bool,
    noted: Mutex<BTreeMap<PathBuf, String>>,
}

impl<'a> PageRecorder<'a> {
    pub(crate) fn new(base_dir: &'a Path) -> Self {
        Self {
            base_dir,
            recorded: PageDigests::read(base_dir),
            poly_available: crate::cli::pipeline::is_tool_available("poly"),
            noted: Mutex::new(BTreeMap::new()),
        }
    }

    /// Note that the page at `path` comes from `rendered`. `on_disk` is its content when it is
    /// already in its final form; otherwise the stamp is sealed later.
    pub(crate) fn note(&self, path: &Path, rendered: &str, on_disk: Option<&str>) {
        if !is_formatted_page(path, rendered) {
            return;
        }
        let mut entry = digest(&self.recorded.rules, rendered);
        if let Some(stamp) = on_disk.and_then(intact_stamp) {
            entry = format!("{entry}:{stamp}");
        }
        self.noted
            .lock()
            .expect("page-digest mutex poisoned")
            .insert(path.to_path_buf(), entry);
    }

    /// Whether a writer without `poly` must leave `existing` alone: it is the page written from
    /// this very render, so writing would only undo the formatting.
    pub(crate) fn keeps_formatted_page(&self, path: &Path, existing: &str, rendered: &str) -> bool {
        !self.poly_available
            && is_formatted_page(path, rendered)
            && self.recorded.matches(self.base_dir, path, existing, rendered) == Some(true)
    }

    /// Write the noted pages to the record and drop those of pages that are gone.
    pub(crate) fn commit(self) -> anyhow::Result<()> {
        let noted = self.noted.into_inner().expect("page-digest mutex poisoned");
        if noted.is_empty() {
            return Ok(());
        }
        let base_dir = self.base_dir;
        update_pages(base_dir, |pages| {
            let before = pages.clone();
            for (path, entry) in &noted {
                pages.insert(page_key(base_dir, path), entry.clone());
            }
            pages.retain(|page, _| base_dir.join(page).is_file());
            *pages != before
        })
    }
}

/// A page `finalize_hashes` has seen.
pub(crate) struct Stamped {
    pub(crate) path: PathBuf,
    pub(crate) stamp: String,
    /// Whether the stamp was written just now, after alef formatted the page.
    pub(crate) restamped: bool,
}

/// Add the final stamps to the entries, each in the nearest generation record above its page. An
/// entry still waiting for a stamp takes it, and so does any entry of a restamped page. A stamp
/// that was already on disk never replaces a recorded one.
pub(crate) fn seal_page_stamps(stamped: &[Stamped]) -> anyhow::Result<()> {
    let mut by_root: BTreeMap<&Path, Vec<&Stamped>> = BTreeMap::new();
    for page in stamped {
        let mut parents = page.path.ancestors().skip(1);
        if let Some(root) = parents.find(|dir| dir.join(GENERATION_RECORD).is_file()) {
            by_root.entry(root).or_default().push(page);
        }
    }
    for (root, pages_of_root) in by_root {
        update_pages(root, |pages| {
            let mut changed = false;
            for page in &pages_of_root {
                let Some(entry) = pages.get_mut(&page_key(root, &page.path)) else {
                    continue;
                };
                let (digest, sealed) = entry.split_once(':').unwrap_or((entry, ""));
                if sealed != page.stamp && (sealed.is_empty() || page.restamped) {
                    *entry = format!("{digest}:{}", page.stamp);
                    changed = true;
                }
            }
            changed
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::TextReplacement;
    use crate::test_support::CwdGuard;

    const RENDER: &str = "<!-- This file is auto-generated by alef -->\n# Title\n";
    const FORMATTED: &str = "<!-- This file is auto-generated by alef -->\n\n# Title\n";

    fn stamped(body: &str) -> String {
        hash::inject_hash_line(body, &hash::compute_file_hash(body))
    }

    /// A page written from [`RENDER`], then formatted and sealed.
    fn formatted_page(base_dir: &Path) -> (PathBuf, String) {
        let path = base_dir.join("page.md");
        std::fs::write(&path, RENDER).expect("write page");
        let recorder = PageRecorder::new(base_dir);
        recorder.note(&path, RENDER, None);
        recorder.commit().expect("record page");
        let formatted = stamped(FORMATTED);
        std::fs::write(&path, &formatted).expect("format page");
        let stamp = hash::extract_hash(&formatted).expect("stamp");
        seal_page_stamps(&[Stamped {
            path: path.clone(),
            stamp,
            restamped: true,
        }])
        .expect("seal");
        (path, formatted)
    }

    #[test]
    fn a_page_is_vouched_for_only_as_the_file_written_from_the_same_render() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (path, formatted) = formatted_page(dir.path());
        let pages = PageDigests::read(dir.path());
        let matches = |existing: &str, rendered: &str| pages.matches(dir.path(), &path, existing, rendered);

        assert_eq!(matches(&formatted, RENDER), Some(true));
        assert_eq!(matches(&formatted, &format!("{RENDER}More.\n")), Some(false));
        assert_eq!(matches(&format!("{formatted}Edited.\n"), RENDER), None);
        assert_eq!(matches(&stamped(&format!("{FORMATTED}An older page.\n")), RENDER), None);
    }

    #[test]
    fn only_a_restamp_replaces_a_recorded_stamp() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (path, formatted) = formatted_page(dir.path());
        let other = stamped(&format!("{FORMATTED}Other.\n"));
        let seal = |restamped| {
            let stamp = hash::extract_hash(&other).expect("stamp");
            let page = Stamped {
                path: path.clone(),
                stamp,
                restamped,
            };
            seal_page_stamps(&[page]).expect("seal");
            let pages = PageDigests::read(dir.path());
            pages.matches(dir.path(), &path, &formatted, RENDER)
        };

        assert_eq!(seal(false), Some(true));
        assert_eq!(seal(true), None);
    }

    #[test]
    fn changing_or_removing_a_replacement_rule_changes_every_digest() {
        let dir = tempfile::tempdir().expect("tempdir");
        let rule = TextReplacement {
            path: "*.md".to_string(),
            search: "a".to_string(),
            replace: "b".to_string(),
        };
        let sync = SyncConfig {
            text_replacements: vec![rule],
            ..SyncConfig::default()
        };
        use_replacement_rules(dir.path(), Some(&sync)).expect("use rules");
        let (path, formatted) = formatted_page(dir.path());
        use_replacement_rules(dir.path(), None).expect("remove rules");

        let pages = PageDigests::read(dir.path());

        assert_eq!(pages.matches(dir.path(), &path, &formatted, RENDER), Some(false));
    }

    #[test]
    fn rules_registered_for_the_working_directory_apply_to_a_writer_given_a_dot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let _cwd = CwdGuard::enter(dir.path());
        let cwd = std::env::current_dir().expect("working directory");
        let rule = TextReplacement {
            path: "*.md".to_string(),
            search: "a".to_string(),
            replace: "b".to_string(),
        };
        let sync = SyncConfig {
            text_replacements: vec![rule],
            ..SyncConfig::default()
        };
        use_replacement_rules(&cwd, Some(&sync)).expect("use rules");

        let registered = replacement_rules(&cwd);

        assert!(!registered.is_empty());
        assert_eq!(replacement_rules(Path::new(".")), registered);
        assert_eq!(replacement_rules(Path::new("")), registered);
    }

    #[test]
    fn recording_pages_drops_those_that_are_gone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let [first, second] = ["a.md", "b.md"].map(|page| dir.path().join(page));
        for (path, gone) in [(&first, None), (&second, Some(&first))] {
            if let Some(gone) = gone {
                std::fs::remove_file(gone).expect("remove page");
            }
            std::fs::write(path, RENDER).expect("write page");
            let recorder = PageRecorder::new(dir.path());
            recorder.note(path, RENDER, None);
            recorder.commit().expect("record page");
        }

        assert_eq!(recorded_pages(dir.path()).keys().collect::<Vec<_>>(), ["b.md"]);
    }
}
