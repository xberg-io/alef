//! The generated `cmd/setup` reader must hand `#cgo LDFLAGS` flags only, whatever escape sequences
//! the recorded rustc note carries.

use super::tests::make_config;
use super::*;
use crate::core::ir::ApiSurface;
use crate::test_support::toolchain;

#[test]
fn generated_publication_locks_are_owned_and_keep_build_constraints() {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "1.0.0-rc.38".to_string(),
        ..ApiSurface::default()
    };
    let files = GoBackend.generate_bindings(&api, &make_config()).unwrap();
    for (name, constraint) in [
        ("publication_lock_unix.go", "//go:build linux || darwin"),
        ("publication_lock_windows.go", "//go:build windows"),
        ("publication_lock_other.go", "//go:build !linux && !darwin && !windows"),
    ] {
        let file = files
            .iter()
            .find(|file| file.path.ends_with(format!("cmd/setup/{name}")))
            .unwrap_or_else(|| panic!("missing generated publication lock {name}"));
        assert!(file.generated_header, "{name} must be managed by alef");
        let headered = crate::cli::pipeline::generate::ensure_generated_header(&file.path, &file.content);
        let hash = crate::core::hash::compute_file_hash(&headered);
        let stamped = crate::core::hash::inject_hash_line(&headered, &hash);
        assert!(crate::core::hash::content_has_alef_marker(&stamped), "{name}");
        assert!(stamped.contains(&format!("// alef:hash:{hash}")), "{name}");
        assert!(stamped.contains(&format!("{constraint}\n\npackage main")), "{name}");
        assert_eq!(crate::core::hash::strip_hash_line(&stamped), headered, "{name}");
    }
}

const NATIVE_STATIC_LIBS_READER_TEST: &str = r#"package main

import (
	"os"
	"path/filepath"
	"testing"
)

func TestReadNativeStaticLibsCleansTheNote(t *testing.T) {
	cases := []struct{ name, content, want string }{
		{"reset after the last flag", "-lgcc_s -lc\x1b[0m\n", "-lgcc_s -lc"},
		{"colors and a bell", "\x1b[1;32m-lm\x1b[0m\a\t-ldl\r\n-lpthread\n", "-lm -ldl -lpthread"},
		{"a bare escape", "-lutil\x1b -lrt", "-lutil -lrt"},
		{"a hyperlink ended by a bell", "\x1b]8;;https://example.com\a-lm\x1b]8;;\a -ldl\n", "-lm -ldl"},
		{"a hyperlink ended by ESC backslash", "\x1b]8;;https://example.com\x1b\\-lm\x1b]8;;\x1b\\ -ldl\n", "-lm -ldl"},
		{"another two-byte sequence and a cursor sequence", "\x1bc-lm \x1b[?25l-ldl\x1b[K\n", "-lm -ldl"},
		{"NUL, backspace and delete", "-lm\x00 -l\x08dl\x7f\n", "-lm -ldl"},
		{"an unterminated OSC runs to the end of the input", "-lm \x1b]8;;https://example.com -ldl\n-lc\n", "-lm"},
		{"CSI intermediate bytes", "-lm \x1b[1 q -ldl\n", "-lm -ldl"},
		{"CSI lowest final byte", "-lm \x1b[@ -ldl\n", "-lm -ldl"},
		{"CSI highest final byte", "-lm \x1b[~ -ldl\n", "-lm -ldl"},
		{"two-byte lowest second byte", "-lm \x1b0 -ldl\n", "-lm -ldl"},
		{"two-byte highest second byte", "-lm \x1b~ -ldl\n", "-lm -ldl"},
		{"unit separator", "-lm\x1f -ldl\n", "-lm -ldl"},
		{"CR alone separates", "-lm\r-ldl\n", "-lm -ldl"},
		{"VT and FF separate", "-lm\v-ldl\f-lc\n", "-lm -ldl -lc"},
		{"a clean file is unchanged", "-lgcc_s -lutil -framework CoreFoundation -Wl,--no-as-needed -L/usr/lib\n", "-lgcc_s -lutil -framework CoreFoundation -Wl,--no-as-needed -L/usr/lib"},
		{"bytes that are not UTF-8 pass through", "-lm \xff -l\xc3dl\n", "-lm \xff -l\xc3dl"},
		{"C1 characters are kept", "-l\u0080m \u009f-ldl\n", "-l\u0080m \u009f-ldl"},
	}
	for _, tc := range cases {
		dir := t.TempDir()
		if err := os.WriteFile(filepath.Join(dir, "native-static-libs.txt"), []byte(tc.content), 0o644); err != nil {
			t.Fatal(err)
		}
		got, err := readNativeStaticLibs(dir)
		if err != nil || got != tc.want {
			t.Errorf("%s: got %q, %v; want %q", tc.name, got, err, tc.want)
		}
	}
}
"#;

const UNSUPPORTED_LOCK_TEST: &str = r#"package main

import (
	"errors"
	"fmt"
	"syscall"
	"testing"
)

func TestCacheReadSurvivesAnUnsupportedLock(t *testing.T) {
	broken := errors.New("broken library")
	for name, tc := range map[string]struct {
		lockErr, readErr, want error
		reads                  int
	}{
		"nfs rejects a directory lock": {lockErr: syscall.EBADF, reads: 1},
		"no lock support":              {lockErr: syscall.ENOLCK, reads: 1},
		"a bad cache still fails":      {lockErr: syscall.EBADF, readErr: broken, want: broken, reads: 1},
		"another lock error":           {lockErr: syscall.EACCES, want: syscall.EACCES},
		"a locked read":                {reads: 1},
	} {
		reads := 0
		err := readWithOptionalLock(func(operation func() error) error {
			if tc.lockErr != nil {
				return fmt.Errorf("acquire lock: %w", tc.lockErr)
			}
			return operation()
		}, func() error {
			reads++
			return tc.readErr
		})
		if !errors.Is(err, tc.want) || (tc.want == nil && err != nil) || reads != tc.reads {
			t.Errorf("%s: %v after %d reads", name, err, reads)
		}
	}
}
"#;

#[test]
fn generated_setup_reads_a_cache_that_cannot_be_locked() {
    run_setup_test(
        "TestCacheReadSurvivesAnUnsupportedLock",
        UNSUPPORTED_LOCK_TEST,
        &make_config(),
    );
}

#[test]
fn generated_setup_reads_every_published_cache_through_the_optional_lock() {
    let files = GoBackend
        .generate_bindings(&ApiSurface::default(), &make_config())
        .unwrap();
    let setup = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("cmd/setup/main.go"))
        .expect("cmd/setup/main.go must be generated");
    // Only a writer may require the lock; `cacheDir` is only ever read. ~keep
    assert!(
        !setup.content.contains("withNativePublicationLock(cacheDir, link, func"),
        "a read of the cache requires a lock it may not support"
    );
    assert!(
        setup
            .content
            .contains("return readPublishedNativeLibrary(cacheDir, link, func() error {")
    );
}

#[test]
fn generated_setup_reader_returns_flags_only() {
    run_setup_test(
        "TestReadNativeStaticLibsCleansTheNote",
        NATIVE_STATIC_LIBS_READER_TEST,
        &make_config(),
    );
}

#[test]
fn generated_setup_requires_archive_basenames() {
    run_setup_test(
        "TestArchiveBasenameRequiresAFileName",
        include_str!("setup_soname_test.go"),
        &make_config(),
    );
}

#[cfg(target_os = "linux")]
#[test]
fn generated_linux_setup_checks_the_native_runtime_name() {
    let mut config = make_config();
    config.ffi.as_mut().unwrap().abi_version = Some(42);
    run_setup_test(
        "TestLinuxSetupRequiresMatchingRuntimeName",
        include_str!("setup_soname_test.go"),
        &config,
    );
}

#[cfg(target_os = "linux")]
#[test]
fn generated_linux_setup_serializes_publication_writers() {
    run_setup_test(
        "TestLinuxPublicationWritersSerialize",
        include_str!("setup_soname_test.go"),
        &make_config(),
    );
}

#[cfg(target_os = "linux")]
#[test]
fn generated_linux_setup_releases_publication_lock_on_process_exit() {
    run_setup_test(
        "TestLinuxPublicationLockReleasedOnProcessExit",
        include_str!("setup_soname_test.go"),
        &make_config(),
    );
}

fn run_setup_test(name: &str, fixture: &str, config: &ResolvedCrateConfig) {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "1.0.0-rc.38".to_string(),
        ..ApiSurface::default()
    };
    let files = GoBackend.generate_bindings(&api, config).unwrap();
    let setup = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("cmd/setup/main.go"))
        .expect("cmd/setup/main.go must be generated");
    let Some(go) = toolchain::GO.open() else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    let setup_path = temp.path().join("main.go");
    std::fs::write(&setup_path, &setup.content).unwrap();
    let reader_test_path = temp.path().join("main_test.go");
    std::fs::write(&reader_test_path, fixture).unwrap();
    let lock_name = if cfg!(any(target_os = "linux", target_os = "macos")) {
        "publication_lock_unix.go"
    } else if cfg!(target_os = "windows") {
        "publication_lock_windows.go"
    } else {
        "publication_lock_other.go"
    };
    let lock = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(&format!("cmd/setup/{lock_name}")))
        .expect("cmd/setup publication lock must be generated");
    let lock_path = temp.path().join(lock_name);
    std::fs::write(&lock_path, &lock.content).unwrap();
    let output = std::process::Command::new(go)
        .args([
            "test",
            "-run",
            name,
            "-v",
            setup_path.to_str().unwrap(),
            lock_path.to_str().unwrap(),
            reader_test_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(&format!("--- PASS: {name}")),
        "generated cmd/setup fixture {name} failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
