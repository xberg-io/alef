//! Go gets the error type that declares the failing variant, whichever it is (#1443).

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;
#[path = "support/go_probe.rs"]
mod go_probe;

/// `Failed` is also a variant of the core's `NapError`, so its name alone does not name the type.
const FIXTURE: &str = r#"
#[derive(Debug, thiserror::Error)]
pub enum BindError {
    #[error("bind failed")]
    Failed,
    #[error("address taken")]
    Taken,
}

pub fn bind(taken: bool) -> Result<u32, BindError> {
    Err(if taken { BindError::Taken } else { BindError::Failed })
}

pub fn stall() -> Result<u32, NapError> {
    Err(NapError::Failed)
}
"#;

const PROBE: &str = r#"package main

import (
	"errors"
	"fmt"

	sample "samplecore"
)

func report(err error) {
	var bind *sample.BindError
	var nap *sample.NapError
	fmt.Println(
		errors.As(err, &bind),
		errors.As(err, &nap),
		errors.Is(err, sample.ErrBindFailed),
		errors.Is(err, sample.ErrTaken),
		errors.Is(err, sample.ErrNapFailed),
		err,
	)
}

func main() {
	_, failed := sample.Bind(false)
	report(failed)
	_, taken := sample.Bind(true)
	report(taken)
	_, stalled := sample.Stall()
	report(stalled)
}
"#;

#[test]
#[ignore = "requires Cargo FFI dependencies, Go"]
fn should_return_the_declaring_error_type_from_go() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare(root, FIXTURE);
    assert_eq!(api.errors.len(), 2, "two error types");

    let output = go_probe::run_go_probe(root, &api, &config, PROBE);

    assert_eq!(
        output.trim_end(),
        "true false true false false bind failed\n\
         true false false true false address taken\n\
         false true false false true nap failed"
    );
}
