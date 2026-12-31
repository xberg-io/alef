//! A Go package over a surface with an excluded byte-carrying type compiles against the FFI crate (#1440).

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;
#[path = "support/go_probe.rs"]
mod go_probe;

const FIXTURE: &str = r#"
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ResponseSnapshot {
    pub body: Vec<u8>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Exchange {
    pub request: Vec<u8>,
    pub snapshot: Option<ResponseSnapshot>,
}

pub fn fetch_exchange() -> Result<Exchange, NapError> {
    Ok(Exchange {
        request: vec![1, 2, 3],
        snapshot: None,
    })
}
"#;

const PROBE: &str = r#"package main

import (
	"fmt"

	sample "samplecore"
)

func main() {
	exchange, err := sample.FetchExchange()
	if err != nil {
		panic(err)
	}
	fmt.Println(exchange.Request)
}
"#;

#[test]
#[ignore = "requires Cargo FFI dependencies, Go"]
fn should_compile_the_go_package_when_a_type_with_bytes_is_excluded() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, mut config) = ffi_cancel::prepare(root, FIXTURE);
    config
        .ffi
        .as_mut()
        .expect("ffi configuration")
        .exclude_types
        .push("ResponseSnapshot".to_owned());

    let output = go_probe::run_go_probe(root, &api, &config, PROBE);

    assert_eq!(output.trim_end(), "[1 2 3]");
}
