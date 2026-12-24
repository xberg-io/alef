use super::files::csharp_file_header;

/// `NativeAbiCheck.cs`: a static constructor on `NativeMethods` that refuses a native library
/// built for another C ABI before the first call into it.
pub(super) fn generate(namespace: &str, prefix: &str, version: u32) -> String {
    format!(
        r#"{header}using System;
using System.Runtime.InteropServices;

namespace {namespace};

internal static partial class NativeMethods
{{
    static NativeMethods()
    {{
        var loaded = NativeAbiVersion();
        if (loaded != {version}u)
        {{
            throw new InvalidOperationException(
                $"native library ABI version {{loaded}}, bindings expect {version}");
        }}
    }}

    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl, EntryPoint = "{prefix}_abi_version")]
    private static extern uint NativeAbiVersion();
}}
"#,
        header = csharp_file_header()
    )
}
