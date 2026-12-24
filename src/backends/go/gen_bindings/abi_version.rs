/// `abi_version.go`: refuse to start against a native library built for another C ABI.
pub(super) fn generate(package: &str, ffi_prefix: &str, ffi_header: &str, version: u32) -> String {
    format!(
        r#"package {package}

/*
#cgo CFLAGS: -I${{SRCDIR}}/include
#include "{ffi_header}"
*/
import "C"

import "fmt"

func init() {{
	if loaded := uint32(C.{ffi_prefix}_abi_version()); loaded != {version} {{
		panic(fmt.Sprintf("{package}: native library ABI version %d, bindings expect {version}", loaded))
	}}
}}
"#
    )
}
