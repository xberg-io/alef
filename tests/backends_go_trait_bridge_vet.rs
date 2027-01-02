//! `go vet` accepts the generated Go trait bridge: a `cgo.Handle` is an integer, so converting it to
//! `unsafe.Pointer` in Go is reported as a misuse (#1251).
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::backends::go::GoBackend;
use alef::core::config::Language;
use std::process::Command;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const CORE: &str = r#"
use std::sync::Arc;

pub type Error = String;

pub trait Plugin: Send + Sync {
    fn name(&self) -> &str;
    fn version(&self) -> String;
    fn initialize(&self) -> Result<(), String>;
    fn shutdown(&self) -> Result<(), String>;
}

pub trait OcrBackend: Plugin {
    fn recognize(&self, image: String) -> Result<String, String>;
    /// Exported as `goOcrBackendUserData`, the name a helper built from the trait alone would take.
    fn user_data(&self, key: String) -> Result<String, String>;
}

#[doc(hidden)]
pub struct OcrRegistry;

impl OcrRegistry {
    pub fn write(&self) -> OcrRegistry {
        OcrRegistry
    }

    pub fn register(&mut self, backend: Arc<dyn OcrBackend>) -> Result<(), String> {
        let _ = backend;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        let _ = name;
        Ok(())
    }
}

#[doc(hidden)]
pub fn ocr_registry() -> OcrRegistry {
    OcrRegistry
}
"#;

const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi", "go"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.scaffold]
repository = "https://example.invalid/sample"
authors = ["Sample <sample@example.invalid>"]
license = "MIT"
description = "Sample"

[crates.ffi]
prefix = "demo_kit"
lib_name = "sample_core_ffi"

[[crates.trait_bridges]]
trait_name = "OcrBackend"
super_trait = "Plugin"
register_fn = "register_ocr_backend"
registry_getter = "sample_core::ocr_registry"
"#;

fn vet_generated_trait_bridge(core: &str, config: &str, project: &str) {
    check_generated_trait_bridge(core, "", config, project, &["vet", "-mod=mod", "."], &[]);
}

/// Run `go` in the generated package after adding `extra` files to it.
fn check_generated_trait_bridge(
    core: &str,
    core_dependencies: &str,
    config: &str,
    project: &str,
    go: &[&str],
    extra: &[(&str, &str)],
) {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), core, core_dependencies, config);
    fixture.generate(Language::Ffi, &FfiBackend);
    let go_files = fixture.generate(Language::Go, &GoBackend);
    let library_dir = fixture.build_ffi(project);

    let bridges = go_files
        .iter()
        .find(|path| path.ends_with("trait_bridges.go"))
        .expect("trait bridge file");
    let package_dir = bridges.parent().expect("Go package directory");
    let header = fixture.header_path();
    ffi_fixture::write(
        &package_dir
            .join("include")
            .join(header.file_name().expect("header name")),
        &std::fs::read_to_string(&header).expect("generated header"),
    );

    for (name, content) in extra {
        ffi_fixture::write(&package_dir.join(name), content);
    }
    ffi_fixture::run(
        Command::new("go")
            .args(go)
            .current_dir(package_dir)
            .env("GOWORK", "off")
            .env("CGO_LDFLAGS", format!("-L{0} -Wl,-rpath,{0}", library_dir.display()))
            .env("LD_LIBRARY_PATH", &library_dir)
            .env("DYLD_LIBRARY_PATH", &library_dir),
    );
}

#[test]
fn should_pass_go_vet_on_the_generated_trait_bridge() {
    vet_generated_trait_bridge(CORE, ALEF_TOML, "ffi-go-trait-bridge-vet");
}

/// Without a `super_trait` the vtable has no lifecycle slots and the caller names the plugin.
#[test]
fn should_pass_go_vet_on_a_trait_bridge_without_a_super_trait() {
    let config = ALEF_TOML.replace("super_trait = \"Plugin\"\n", "");
    let core = CORE.replace("trait OcrBackend: Plugin", "trait OcrBackend: Send + Sync");
    assert_ne!(config, ALEF_TOML);
    assert_ne!(core, CORE);
    vet_generated_trait_bridge(&core, &config, "ffi-go-trait-bridge-vet-no-super-trait");
}

/// A trait whose reply and write-back can hold a value `encoding/json` refuses (NaN).
const MARSHAL_CORE: &str = r#"
use std::sync::Arc;

pub type Error = String;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Score {
    pub value: f64,
}

pub trait Scorer: Send + Sync {
    fn score(&self, text: String) -> Result<Score, String>;
    fn adjust(&self, score: &mut Score) -> Result<(), String>;
    fn touch(&self, score: &mut Score);
    fn reset(&self);
    fn dimensions(&self) -> usize;
}

#[doc(hidden)]
pub struct ScorerRegistry;

impl ScorerRegistry {
    pub fn write(&self) -> ScorerRegistry {
        ScorerRegistry
    }

    pub fn register(&mut self, backend: Arc<dyn Scorer>) -> Result<(), String> {
        let _ = backend;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        let _ = name;
        Ok(())
    }
}

#[doc(hidden)]
pub fn scorer_registry() -> ScorerRegistry {
    ScorerRegistry
}
"#;

/// Calls the trampolines as Rust would; a `_test.go` file cannot import `C`.
const MARSHAL_PROBE: &str = r#"package sample

/*
#include <stdint.h>
#include <stdlib.h>
*/
import "C"

import (
	"math"
	"runtime/cgo"
	"unsafe"
)

type nanScorer struct{}

func (nanScorer) Name() string      { return "nan" }
func (nanScorer) Version() string   { return "1" }
func (nanScorer) Initialize() error { return nil }
func (nanScorer) Shutdown() error   { return nil }

func (nanScorer) Score(string) (Score, error) { return Score{Value: math.NaN()}, nil }

func (nanScorer) Adjust(score *Score) error {
	score.Value = math.NaN()
	return nil
}

func (nanScorer) Touch(score *Score) { score.Value = math.NaN() }

func (nanScorer) Reset() {}

func (nanScorer) Dimensions() uint { return 384 }

func probeInfallible() (dimensions int, written bool) {
	handle := cgo.NewHandle(Scorer(nanScorer{}))
	defer handle.Delete()
	score := C.CString(`{"value":1}`)
	defer C.free(unsafe.Pointer(score))
	var out *C.char
	goScorerTouch(C.uintptr_t(handle), score, &out)
	goScorerReset(C.uintptr_t(handle))
	return int(goScorerDimensions(C.uintptr_t(handle))), out != nil
}

type probeReply struct {
	status  int
	message string
	written bool
}

func probe(call func(handle C.uintptr_t, out, outError **C.char) C.int32_t) probeReply {
	handle := cgo.NewHandle(Scorer(nanScorer{}))
	defer handle.Delete()
	var out, outError *C.char
	status := call(C.uintptr_t(handle), &out, &outError)
	reply := probeReply{status: int(status), written: out != nil}
	if outError != nil {
		reply.message = C.GoString(outError)
		C.free(unsafe.Pointer(outError))
	}
	return reply
}

func probeScore() probeReply {
	text := C.CString("text")
	defer C.free(unsafe.Pointer(text))
	return probe(func(handle C.uintptr_t, out, outError **C.char) C.int32_t {
		return goScorerScore(handle, text, out, outError)
	})
}

func probeAdjust() probeReply {
	score := C.CString(`{"value":1}`)
	defer C.free(unsafe.Pointer(score))
	return probe(func(handle C.uintptr_t, out, outError **C.char) C.int32_t {
		return goScorerAdjust(handle, score, out, outError)
	})
}
"#;

const MARSHAL_TEST: &str = r#"package sample

import (
	"strings"
	"testing"
)

func TestAnUnencodableReplyFailsTheCallback(t *testing.T) {
	for name, reply := range map[string]probeReply{"result": probeScore(), "write-back": probeAdjust()} {
		if reply.status != 1 || reply.written || !strings.Contains(reply.message, "NaN") {
			t.Errorf("%s: %+v", name, reply)
		}
	}
}

func TestSlotsWithoutAnErrorReturnTheirValueAndSkipAnUnencodableWriteback(t *testing.T) {
	if dimensions, written := probeInfallible(); dimensions != 384 || written {
		t.Errorf("dimensions %d, written %v", dimensions, written)
	}
}
"#;

#[test]
fn should_fail_a_callback_whose_reply_cannot_be_encoded() {
    let config = ALEF_TOML
        .replace("super_trait = \"Plugin\"\n", "")
        .replace("OcrBackend", "Scorer")
        .replace("register_ocr_backend", "register_scorer")
        .replace("ocr_registry", "scorer_registry");
    check_generated_trait_bridge(
        MARSHAL_CORE,
        "serde = { version = \"1\", features = [\"derive\"] }\n",
        &config,
        "ffi-go-trait-bridge-marshal-error",
        &["test", "-mod=mod", "-count=1", "."],
        &[("probe.go", MARSHAL_PROBE), ("probe_test.go", MARSHAL_TEST)],
    );
}
