//! Dedicated C# visitor-bridge generation (callbacks-struct ABI, "Path 1").
//!
//! A visitor trait bridge (configured with `context_type` + `result_type`) is wired
//! through the canonical visitor-callbacks struct shared with the Go and Java bindings
//! — NOT the generic trait-bridge vtable ("Path 2") that targets
//! `{prefix}_register_{trait}`.
//!
//! The unmanaged block emitted here is `user_data` followed by one function pointer per
//! visit method. Each callback receives `(ctx, user_data, ...params..., out_custom, out_len)`
//! and returns an i32 visit-result code; for the string-payload variants it writes a heap
//! C string into `*out_custom` (and its byte length into `*out_len`) that the Rust side
//! takes ownership of and frees with the system allocator.
//!
//! The context struct mirrors `codegen::visitor_context_abi` and the result codes come from
//! `codegen::visitor_result`, the same derivations the FFI backend emits its side from. ~keep

use crate::backends::csharp::type_map::csharp_type_for_dto_field;
use crate::backends::ffi::gen_visitor::callback_specs_from_trait;
use crate::codegen::naming::{csharp_type_name, csharp_variant_name, to_csharp_name};
use crate::codegen::visitor_context_abi::{ContextFieldShape, ContextScalar, context_abi};
use crate::codegen::visitor_result::{VisitorResultMetadata, required_visitor_result_metadata};
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{ApiSurface, FieldDef, MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};
use heck::ToLowerCamelCase;
use std::collections::HashSet;

/// Per-parameter marshalling spec for one non-context visit parameter.
struct ParamSpec {
    /// Unmanaged delegate parameter declaration(s), e.g. `IntPtr text` or
    /// `IntPtr cells, UIntPtr cellsCount`.
    delegate_decl: String,
    /// Expression that converts the unmanaged param(s) to the managed interface argument,
    /// e.g. `Str(text)`, `ordered != 0`, `DecodeStringArray(cells, cellsCount)`.
    call_arg: String,
}

/// Map a non-context visit parameter to its unmanaged delegate decl + managed call arg.
fn param_spec(param: &ParamDef, camel: &str) -> ParamSpec {
    let cs_type = csharp_type_for_dto_field(&param.ty).to_string();
    match &param.ty {
        // An absent `Option<&str>` arrives as "", so the signature stays `string`. ~keep
        TypeRef::String => ParamSpec {
            delegate_decl: format!("IntPtr {camel}"),
            call_arg: format!("Str({camel})"),
        },
        TypeRef::Primitive(PrimitiveType::Bool) => ParamSpec {
            delegate_decl: format!("int {camel}"),
            call_arg: format!("{camel} != 0"),
        },
        TypeRef::Primitive(PrimitiveType::Usize | PrimitiveType::U64 | PrimitiveType::I64) => ParamSpec {
            delegate_decl: format!("UIntPtr {camel}"),
            call_arg: format!("unchecked(({cs_type})(ulong){camel})"),
        },
        TypeRef::Primitive(_) => ParamSpec {
            delegate_decl: format!("uint {camel}"),
            call_arg: format!("unchecked(({cs_type}){camel})"),
        },
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String) => ParamSpec {
            delegate_decl: format!("IntPtr {camel}, UIntPtr {camel}Count"),
            call_arg: format!("DecodeStringArray({camel}, {camel}Count)"),
        },
        // A named parameter other than the context has no C argument.
        _ => ParamSpec {
            delegate_decl: String::new(),
            call_arg: "default!".to_string(),
        },
    }
}

fn is_context(param: &ParamDef, context_type: &str) -> bool {
    matches!(&param.ty, TypeRef::Named(name) if name == context_type)
}

/// Emit the `interface I{Trait}` declaration matching the callbacks the FFI struct carries.
fn emit_interface(
    out: &mut String,
    trait_pascal: &str,
    result_type: &str,
    methods: &[&MethodDef],
    visible: &HashSet<&str>,
) {
    out.push_str("/// <summary>\n");
    out.push_str(&format!(
        "/// Bridge interface for {trait_pascal} trait implementation via native FFI\n"
    ));
    out.push_str("/// </summary>\n");
    out.push_str(&format!("public interface I{trait_pascal} {{\n"));
    for method in methods {
        let pascal = to_csharp_name(&method.name);
        let params = method
            .params
            .iter()
            .map(|p| {
                let ty = crate::backends::csharp::trait_bridge::csharp_type_visible_pub(&p.ty, visible);
                format!("{} {}", ty, to_csharp_name(&p.name))
            })
            .collect::<Vec<_>>()
            .join(", ");
        out.push_str(&format!("\n    /// <summary>{}</summary>\n", method.name));
        out.push_str(&format!("    {result_type} {pascal}({params});\n"));
    }
    out.push_str("}\n\n");
}

fn native_type(scalar: ContextScalar) -> &'static str {
    match scalar {
        ContextScalar::Pointer => "IntPtr",
        ContextScalar::I8 => "sbyte",
        ContextScalar::U8 => "byte",
        ContextScalar::I16 => "short",
        ContextScalar::U16 => "ushort",
        ContextScalar::I32 => "int",
        ContextScalar::U32 => "uint",
        ContextScalar::I64 => "long",
        ContextScalar::U64 => "ulong",
        ContextScalar::Isize => "nint",
        ContextScalar::Usize => "nuint",
    }
}

/// The `repr(C)` mirror of the FFI context struct and the constructor arguments decoding it.
fn context_decoding(context_def: &TypeDef, api: &ApiSurface) -> (String, String) {
    let abi = context_abi(context_def, api);
    let members = abi
        .fields
        .iter()
        .map(|field| {
            format!(
                "        public {} {};\n",
                native_type(field.scalar),
                to_csharp_name(&field.name)
            )
        })
        .collect::<String>();
    let arguments = crate::codegen::shared::binding_fields(&context_def.fields)
        .map(|field| {
            let shape = abi.field(&field.name).map(|abi_field| abi_field.shape);
            format!("            {}", context_argument(field, shape))
        })
        .collect::<Vec<_>>()
        .join(",\n");
    (members, arguments)
}

/// A record component the C struct does not carry gets the C# default.
fn context_argument(field: &FieldDef, shape: Option<ContextFieldShape>) -> String {
    let name = to_csharp_name(&field.name);
    let cs_type = csharp_type_for_dto_field(&field.ty).to_string();
    match shape {
        Some(ContextFieldShape::RequiredString) => format!("Str(native.{name})"),
        Some(ContextFieldShape::OptionalString) => {
            format!("native.{name} == IntPtr.Zero ? null : Str(native.{name})")
        }
        Some(ContextFieldShape::Bool) => format!("native.{name} != 0"),
        Some(ContextFieldShape::Integer | ContextFieldShape::Enum) => format!("unchecked(({cs_type})native.{name})"),
        None => "default!".to_string(),
    }
}

/// `switch` cases turning a managed result into the FFI return code and payload.
fn result_cases(result_type: &str, enum_def: &crate::core::ir::EnumDef, metadata: &VisitorResultMetadata) -> String {
    let variant_name = |name: &str| csharp_variant_name(name);
    let mut cases = String::new();
    for variant in &metadata.unit_variants {
        cases.push_str(&format!(
            "            case {result_type}.{}:\n                return {};\n",
            variant_name(&variant.name),
            variant.code
        ));
    }
    for variant in &metadata.string_payload_variants {
        let Some(field) = enum_def
            .variants
            .iter()
            .find(|candidate| candidate.name == variant.name)
            .and_then(|candidate| candidate.fields.first())
        else {
            continue;
        };
        let property = crate::backends::csharp::gen_visitor::payload_property(&field.name);
        cases.push_str(&format!(
            "            case {result_type}.{} payload:\n                WriteCustom(payload.{property}, outCustom, outLen);\n                return {};\n",
            variant_name(&variant.name),
            variant.code
        ));
    }
    cases
}

/// Generate the interface + callbacks-struct bridge class for a visitor trait bridge.
///
/// Appends to `out`. The context and result types are the records `gen_visitor` emits under the
/// configured names. Nothing is appended when either is not in `api`.
pub fn gen_visitor_bridge(
    out: &mut String,
    trait_def: &TypeDef,
    bridge_cfg: &TraitBridgeConfig,
    api: &ApiSurface,
    visible_type_names: &HashSet<&str>,
) {
    let trait_name = &bridge_cfg.trait_name;
    let context_def = bridge_cfg
        .context_type
        .as_deref()
        .and_then(|name| api.types.iter().find(|typ| typ.name == name && !typ.is_trait));
    let enum_def = bridge_cfg
        .result_type
        .as_deref()
        .and_then(|name| api.enums.iter().find(|enum_def| enum_def.name == name));
    let metadata = required_visitor_result_metadata(api, bridge_cfg);
    let (Some(context_def), Some(enum_def), Ok(metadata)) = (context_def, enum_def, metadata) else {
        tracing::warn!("gen_visitor(csharp): skip bridge `{trait_name}` — context_type or result_type is unusable");
        return;
    };

    let trait_pascal = csharp_type_name(trait_name);
    let context_type = csharp_type_name(&context_def.name);
    let result_type = csharp_type_name(&enum_def.name);
    let callback_names: HashSet<String> = callback_specs_from_trait(trait_def, Some(bridge_cfg))
        .into_iter()
        .map(|spec| spec.name)
        .collect();
    let methods: Vec<&MethodDef> = trait_def
        .methods
        .iter()
        .filter(|method| callback_names.contains(&method.name))
        .collect();

    emit_interface(out, &trait_pascal, &result_type, &methods, visible_type_names);

    let bridge = format!("{trait_pascal}Bridge");
    let num_methods = methods.len();
    let slot_count = num_methods + 2;
    let (context_members, context_arguments) = context_decoding(context_def, api);
    let result_cases = result_cases(&result_type, enum_def, &metadata);
    let default_code = metadata.default_variant.code;

    let mut delegate_decls = String::new();
    let mut write_slots = String::new();
    let mut callbacks = String::new();

    for (idx, method) in methods.iter().enumerate() {
        let pascal = to_csharp_name(&method.name);
        let fn_name = format!("{pascal}Fn");
        let cb_name = format!("{pascal}Callback");
        let slot = idx + 2;

        let mut delegate_params: Vec<String> = Vec::new();
        let mut call_args: Vec<String> = Vec::new();
        for p in &method.params {
            if bridge_cfg
                .context_type
                .as_deref()
                .is_some_and(|context| is_context(p, context))
            {
                call_args.push("DecodeContext(ctx)".to_string());
                continue;
            }
            let spec = param_spec(p, &p.name.to_lower_camel_case());
            if !spec.delegate_decl.is_empty() {
                delegate_params.push(spec.delegate_decl);
            }
            call_args.push(spec.call_arg);
        }

        let mut sig_parts = vec!["IntPtr ctx".to_string(), "IntPtr userData".to_string()];
        sig_parts.extend(delegate_params.iter().cloned());
        sig_parts.push("IntPtr outCustom".to_string());
        sig_parts.push("IntPtr outLen".to_string());
        delegate_decls.push_str("    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]\n");
        delegate_decls.push_str(&format!(
            "    private delegate int {fn_name}({});\n",
            sig_parts.join(", ")
        ));

        write_slots.push_str(&format!("        WriteSlot({slot}, new {fn_name}({cb_name}));\n"));

        callbacks.push_str(&format!(
            "    private int {cb_name}({}) =>\n        Dispatch(userData, outCustom, outLen, v => v.{pascal}({}));\n",
            sig_parts.join(", "),
            call_args.join(", ")
        ));
    }

    out.push_str(&format!(
        r#"/// <summary>
/// Manages the native visitor callbacks struct and managed delegates for an
/// I{trait_pascal} implementation.
///
/// ABI (Path 1, the canonical visitor callbacks struct shared with Go and Java):
/// the unmanaged block is `user_data`, an allocator-matched string destructor, then one function pointer per visit
/// method. Each callback receives `(ctx, user_data, ...params..., out_custom, out_len)`
/// and returns the i32 code of the chosen {result_type} variant. For a variant carrying a
/// string the callback writes a heap C string
/// into *out_custom and its byte length into *out_len; the Rust side takes ownership
/// and frees it.
/// </summary>
public sealed class {bridge} : IDisposable {{

    internal readonly I{trait_pascal} _impl;
    private readonly GCHandle _implHandle;
    // Pointer to the unmanaged visitor callbacks struct.
    internal IntPtr _vtable;
    private bool _disposed;
    // Keep all delegates alive for the lifetime of the bridge: Rust holds raw function
    // pointers obtained via GetFunctionPointerForDelegate, which become invalid if the
    // delegate is collected.
    private readonly List<object> _delegateRoots;
    internal readonly IntPtr _bridgeId;
    private int _callbackRefCount = 0;
    // The first exception a visit method threw, rethrown once the native call returns.
    internal global::System.Runtime.ExceptionServices.ExceptionDispatchInfo? VisitorError {{ get; private set; }}

    // Static registry: maps bridge ID (used as the FFI user_data) to bridge instance,
    // so callbacks can recover the managed impl and the bridge stays alive while Rust
    // holds the ID.
    internal static readonly Dictionary<IntPtr, {bridge}> _bridgeRegistry = new();
    internal static int _nextBridgeId = 1;
    internal static readonly object _registryLock = new();

    // Number of pointer-sized slots: user_data + free_string + {num_methods} callbacks.
    private const int CallbackSlotCount = {slot_count};

    // Mirror of the FFI context repr(C) struct.
    [StructLayout(LayoutKind.Sequential)]
    private struct {context_type}Native {{
{context_members}    }}

    // --- Callback delegate signatures (ctx, user_data, ...params..., out_custom, out_len) ---

    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate void FreeStringFn(IntPtr value);

{delegate_decls}
    public {bridge}(I{trait_pascal} impl) {{
        _impl = impl ?? throw new ArgumentNullException(nameof(impl));
        _implHandle = GCHandle.Alloc(impl, GCHandleType.Normal);
        _delegateRoots = new List<object>(CallbackSlotCount);
        _vtable = IntPtr.Zero;
        _disposed = false;
        lock (_registryLock) {{
            _bridgeId = new IntPtr(_nextBridgeId++);
        }}
        BuildCallbacks();
    }}

    private void WriteSlot(int slot, Delegate fn) {{
        _delegateRoots.Add(fn);
        Marshal.WriteIntPtr(_vtable, IntPtr.Size * slot, Marshal.GetFunctionPointerForDelegate(fn));
    }}

    private void BuildCallbacks() {{
        _vtable = Marshal.AllocHGlobal(IntPtr.Size * CallbackSlotCount);
        // Slot 0: user_data — the registry id callbacks use to recover this bridge.
        Marshal.WriteIntPtr(_vtable, 0, _bridgeId);
        WriteSlot(1, new FreeStringFn(FreeString));
        // Remaining slots: function pointers, in callbacks struct field order.
{write_slots}    }}

    private static unsafe void FreeString(IntPtr value) {{
        NativeMemory.Free((void*)value);
    }}

    private void IncrementCallbackRef() {{
        lock (_registryLock) {{
            _callbackRefCount++;
        }}
    }}

    private void DecrementCallbackRef() {{
        lock (_registryLock) {{
            if (_callbackRefCount > 0) {{
                _callbackRefCount--;
            }}
            if (_callbackRefCount == 0 && _disposed) {{
                _bridgeRegistry.Remove(_bridgeId);
            }}
        }}
    }}

    // --- Marshalling helpers ---

    private static string Str(IntPtr p) =>
        p == IntPtr.Zero ? string.Empty : (Marshal.PtrToStringUTF8(p) ?? string.Empty);

    private static {context_type} DecodeContext(IntPtr ctx) {{
        var native = ctx == IntPtr.Zero ? default : Marshal.PtrToStructure<{context_type}Native>(ctx);
        return new {context_type}(
{context_arguments});
    }}

    private static List<string> DecodeStringArray(IntPtr arr, UIntPtr count) {{
        var list = new List<string>();
        if (arr == IntPtr.Zero) {{
            return list;
        }}
        ulong n = (ulong)count;
        for (ulong i = 0; i < n; i++) {{
            var p = Marshal.ReadIntPtr(arr, (int)(i * (ulong)IntPtr.Size));
            list.Add(Str(p));
        }}
        return list;
    }}

    // Encodes a result into the FFI return code + out_custom/out_len protocol. A string payload
    // is heap-allocated via NativeMemory (CRT malloc) so the Rust side can take ownership and
    // free it with the system allocator.
    private static unsafe int EncodeResult({result_type} result, IntPtr outCustom, IntPtr outLen) {{
        switch (result) {{
{result_cases}            default:
                return {default_code};
        }}
    }}

    private static unsafe void WriteCustom(string value, IntPtr outCustom, IntPtr outLen) {{
        var bytes = Encoding.UTF8.GetBytes(value ?? string.Empty);
        byte* buf = (byte*)NativeMemory.Alloc((nuint)(bytes.Length + 1));
        for (int i = 0; i < bytes.Length; i++) {{
            buf[i] = bytes[i];
        }}
        buf[bytes.Length] = 0;
        if (outCustom != IntPtr.Zero) {{
            Marshal.WriteIntPtr(outCustom, (IntPtr)buf);
        }}
        if (outLen != IntPtr.Zero) {{
            Marshal.WriteIntPtr(outLen, (IntPtr)bytes.Length);
        }}
    }}

    // Shared dispatch: recover the bridge from the registry by user_data, invoke the
    // user's visit method, and encode the result. An exception must not unwind across the FFI
    // boundary: it is recorded for the caller and this visit returns the default result.
    private static int Dispatch(IntPtr userData, IntPtr outCustom, IntPtr outLen, Func<I{trait_pascal}, {result_type}> invoke) {{
        {bridge}? bridge = null;
        lock (_registryLock) {{
            if (_bridgeRegistry.TryGetValue(userData, out var found)) {{
                bridge = found;
                bridge.IncrementCallbackRef();
            }}
        }}
        if (bridge == null) {{
            return {default_code};
        }}
        try {{
            return EncodeResult(invoke(bridge._impl), outCustom, outLen);
        }} catch (Exception error) {{
            bridge.VisitorError ??= global::System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(error);
            return {default_code};
        }} finally {{
            try {{ bridge.DecrementCallbackRef(); }} catch {{ /* bridge already removed */ }}
        }}
    }}

    // --- Callbacks ---

{callbacks}
    public void Dispose() {{
        if (_disposed) return;
        _disposed = true;

        if (_vtable != IntPtr.Zero) {{
            Marshal.FreeHGlobal(_vtable);
            _vtable = IntPtr.Zero;
        }}

        if (_implHandle.IsAllocated) {{
            _implHandle.Free();
        }}
        // _delegateRoots is managed; the GC reclaims it once the bridge is unreachable.
    }}
}}

"#
    ));
}
