use crate::core::config::{AdapterConfig, Language, ResolvedCrateConfig};

/// Generate just the function body (what goes inside `{ ... }`) for a sync function adapter.
pub fn generate_body(
    adapter: &AdapterConfig,
    language: Language,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<String> {
    let body = match language {
        Language::Python => gen_python_body(adapter, config),
        Language::Node => gen_node_body(adapter, config),
        Language::Ruby => gen_ruby_body(adapter, config),
        Language::Php => gen_php_body(adapter, config)?,
        Language::Elixir => gen_elixir_body(adapter, config),
        Language::Wasm => gen_wasm_body(adapter, config)?,
        Language::Ffi => gen_ffi_body(adapter, config),
        Language::Go => gen_go_body(adapter, config),
        Language::Java => gen_java_body(adapter, config),
        Language::Csharp => gen_csharp_body(adapter, config),
        Language::R => gen_r_body(adapter, config),
        Language::Rust | Language::C | Language::Jni => {
            anyhow::bail!("Rust/C/JNI do not need generated binding adapters")
        }
        Language::Kotlin
        | Language::KotlinAndroid
        | Language::Swift
        | Language::Dart
        | Language::Gleam
        | Language::Zig => {
            anyhow::bail!("Phase 1: {language} backend not yet implemented")
        }
    };
    Ok(body)
}

/// Build the call arguments with `.into()` conversion.
pub(crate) fn call_args(adapter: &AdapterConfig) -> Vec<String> {
    adapter
        .params
        .iter()
        .map(|p| {
            if p.optional {
                format!("{}.map(Into::into)", p.name)
            } else {
                format!("{}.into()", p.name)
            }
        })
        .collect()
}

fn gen_python_body(adapter: &AdapterConfig, _config: &ResolvedCrateConfig) -> String {
    let core_path = &adapter.core_path;
    let returns = adapter.returns.as_deref().unwrap_or("()");
    let gil_release = adapter.gil_release;

    let args = call_args(adapter);
    let call_str = args.join(", ");

    if gil_release {
        format!(
            "py.allow_threads(|| {{\n        \
                 {core_path}({call_str})\n            \
                 .map({returns}::from)\n            \
                 .map_err(|e| PyErr::new::<PyRuntimeError, _>(e.to_string()))\n    \
             }})"
        )
    } else {
        format!(
            "{core_path}({call_str})\n        \
             .map({returns}::from)\n        \
             .map_err(|e| PyErr::new::<PyRuntimeError, _>(e.to_string()))"
        )
    }
}

fn gen_node_body(adapter: &AdapterConfig, _config: &ResolvedCrateConfig) -> String {
    let core_path = &adapter.core_path;
    let returns = adapter.returns.as_deref().unwrap_or("()");

    let args = call_args(adapter);
    let call_str = args.join(", ");

    format!(
        "{core_path}({call_str})\n        \
         .map({returns}::from)\n        \
         .map_err(alef_napi_err)"
    )
}

fn gen_ruby_body(adapter: &AdapterConfig, _config: &ResolvedCrateConfig) -> String {
    let core_path = &adapter.core_path;
    let returns = adapter.returns.as_deref().unwrap_or("()");

    let args = call_args(adapter);
    let call_str = args.join(", ");

    format!(
        "{core_path}({call_str})\n        \
         .map({returns}::from)\n        \
         .map_err(alef_magnus_err)"
    )
}

fn gen_php_body(adapter: &AdapterConfig, _config: &ResolvedCrateConfig) -> anyhow::Result<String> {
    let core_path = &adapter.core_path;
    let returns = adapter.returns.as_deref();
    if adapter.owner_type.is_none() {
        let args = call_args(adapter).join(", ");
        let map = returns.map_or_else(String::new, |returns| format!(".map({returns}::from)\n        "));
        return Ok(format!("{core_path}({args})\n        {map}.map_err(alef_php_err)"));
    }
    php_method_body(adapter, "self.inner", "&self.inner")
}

/// [`gen_php_body`] for a method of a mutex-held owner, which a call reaches through its lock.
/// A qualified path borrows the guard rather than the handle.
pub(super) fn locked_php_method_body(adapter: &AdapterConfig) -> anyhow::Result<String> {
    let guard = "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)";
    php_method_body(adapter, guard, &format!("&mut {guard}"))
}

/// Only a configured `error_type` says the core method returns a `Result`.
fn php_method_body(adapter: &AdapterConfig, receiver: &str, borrowed: &str) -> anyhow::Result<String> {
    let returns = adapter.returns.as_deref();
    let args = call_args(adapter).join(", ");
    let call = super::rust_callable::receiver_call(&adapter.core_path, receiver, borrowed, &args)?;
    Ok(match (returns, adapter.error_type.is_some()) {
        (Some(returns), true) => format!("{call}\n        .map({returns}::from)\n        .map_err(alef_php_err)"),
        (Some(returns), false) => format!("{returns}::from({call})"),
        (None, true) => format!("{call}\n        .map_err(alef_php_err)"),
        (None, false) => call,
    })
}

fn gen_elixir_body(adapter: &AdapterConfig, _config: &ResolvedCrateConfig) -> String {
    let core_path = &adapter.core_path;
    let returns = adapter.returns.as_deref().unwrap_or("()");

    let args = call_args(adapter);
    let call_str = args.join(", ");

    format!(
        "{core_path}({call_str})\n        \
         .map({returns}::from)\n        \
         .map_err(|e| e.to_string())"
    )
}

fn gen_wasm_body(adapter: &AdapterConfig, config: &ResolvedCrateConfig) -> anyhow::Result<String> {
    crate::backends::wasm::gen_bindings::adapters::generate_body(adapter, config)
}

fn gen_ffi_body(adapter: &AdapterConfig, config: &ResolvedCrateConfig) -> String {
    let core_path = &adapter.core_path;
    let prefix = config.ffi_prefix();
    let name = &adapter.name;
    let _ = prefix;
    let _ = name;

    let conversions: Vec<String> = adapter
        .params
        .iter()
        .filter_map(|p| {
            if p.ty == "String" || p.ty == "&str" {
                Some(format!(
                    "let {name} = unsafe {{ std::ffi::CStr::from_ptr({name}) }}\n        \
                     .to_str()\n        \
                     .unwrap_or_default()\n        \
                     .to_owned();",
                    name = p.name
                ))
            } else {
                None
            }
        })
        .collect();

    let call_args_list: Vec<String> = adapter.params.iter().map(|p| p.name.clone()).collect();
    let call_str = call_args_list.join(", ");
    let conversion_block = if conversions.is_empty() {
        String::new()
    } else {
        format!("{}\n", conversions.join("\n"))
    };

    format!(
        "{conversion_block}\
         match {core_path}({call_str}) {{\n        \
             Ok(result) => {{\n            \
                 let json = serde_json::to_string(&result).unwrap_or_default();\n            \
                 std::ffi::CString::new(json).unwrap_or_default().into_raw()\n        \
             }}\n        \
             Err(e) => {{\n            \
                 update_last_error(e);\n            \
                 std::ptr::null_mut()\n        \
             }}\n    \
         }}"
    )
}

fn gen_go_body(adapter: &AdapterConfig, config: &ResolvedCrateConfig) -> String {
    let name = &adapter.name;
    let prefix = config.ffi_prefix();
    let returns = adapter.returns.as_deref().unwrap_or("string");

    let go_name = to_pascal_case(name);

    let c_call_args: Vec<String> = adapter
        .params
        .iter()
        .map(|p| {
            if p.ty == "String" || p.ty == "&str" {
                format!("C.CString({})", p.name)
            } else {
                format!("C.{}({})", rust_type_to_c_go(&p.ty), p.name)
            }
        })
        .collect();

    let call_str = c_call_args.join(", ");
    let _ = go_name;

    format!(
        "result := C.{prefix}_{name}({call_str})\n    \
         if result == nil {{\n        \
             return nil, fmt.Errorf(\"%s\", lastError())\n    \
         }}\n    \
         defer C.free(unsafe.Pointer(result))\n    \
         var out {returns}\n    \
         if err := json.Unmarshal(cStringBytes(result), &out); err != nil {{\n        \
             return nil, err\n    \
         }}\n    \
         return &out, nil"
    )
}

fn gen_java_body(adapter: &AdapterConfig, config: &ResolvedCrateConfig) -> String {
    let name = &adapter.name;
    let prefix = config.ffi_prefix();

    let arg_pass = if adapter.params.is_empty() {
        String::new()
    } else {
        format!(
            ", {}",
            adapter
                .params
                .iter()
                .map(|p| {
                    if p.ty == "String" || p.ty == "&str" {
                        format!("arena.allocateFrom({})", p.name)
                    } else {
                        p.name.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        )
    };

    format!(
        "try (var arena = Arena.ofConfined()) {{\n\
         \x20           var result = (MemorySegment) {prefix}_{name}.invokeExact(arena{arg_pass});\n\
         \x20           if (result.equals(MemorySegment.NULL)) {{\n\
         \x20               throw new RuntimeException(lastError());\n\
         \x20           }}\n\
         \x20           return result.getString(0);\n\
         \x20       }}"
    )
}

fn gen_csharp_body(adapter: &AdapterConfig, config: &ResolvedCrateConfig) -> String {
    let name = &adapter.name;
    let prefix = config.ffi_prefix();

    let call_args_list: Vec<String> = adapter.params.iter().map(|p| p.name.clone()).collect();
    let call_str = call_args_list.join(", ");

    format!(
        "var ptr = {prefix}_{name}_native({call_str});\n\
         \x20       if (ptr == IntPtr.Zero)\n\
         \x20           throw new InvalidOperationException(GetLastError());\n\
         \x20       try {{ return Marshal.PtrToStringUTF8(ptr)!; }}\n\
         \x20       finally {{ FreeString(ptr); }}"
    )
}

fn gen_r_body(adapter: &AdapterConfig, _config: &ResolvedCrateConfig) -> String {
    let core_path = &adapter.core_path;
    let returns = adapter.returns.as_deref().unwrap_or("Robj");

    let args = call_args(adapter);
    let call_str = args.join(", ");

    format!(
        "{core_path}({call_str})\n        \
         .map({returns}::from)\n        \
         .map_err(|e| extendr_api::Error::Other(e.to_string()))"
    )
}

fn to_pascal_case(s: &str) -> String {
    s.split('_')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().to_string() + chars.as_str(),
            }
        })
        .collect()
}

fn rust_type_to_c_go(ty: &str) -> &str {
    match ty {
        "bool" => "int",
        "i32" => "int",
        "i64" => "longlong",
        "u32" => "uint",
        "u64" => "ulonglong",
        "f32" => "float",
        "f64" => "double",
        _ => "int",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::{AdapterParam, AdapterPattern};

    fn owned_adapter(core_path: &str, returns: Option<&str>, error_type: Option<&str>) -> AdapterConfig {
        AdapterConfig {
            name: "peek".into(),
            pattern: AdapterPattern::SyncFunction,
            core_path: core_path.into(),
            params: vec![AdapterParam {
                name: "name".into(),
                ty: "String".into(),
                optional: false,
            }],
            returns: returns.map(Into::into),
            error_type: error_type.map(Into::into),
            owner_type: Some("Source".into()),
            item_type: None,
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: None,
            skip_languages: Vec::new(),
        }
    }

    fn php_body(adapter: &AdapterConfig) -> String {
        let body = generate_body(adapter, Language::Php, &ResolvedCrateConfig::default()).unwrap();
        syn::parse_str::<syn::Expr>(&body).unwrap_or_else(|error| panic!("{error}: {body}"));
        body
    }

    #[test]
    fn a_php_method_adapter_calls_its_receiver_and_converts_only_what_is_configured() {
        assert_eq!(
            php_body(&owned_adapter("peek", None, None)),
            "self.inner.peek(name.into())"
        );
        assert_eq!(
            php_body(&owned_adapter("peek", Some("String"), None)),
            "String::from(self.inner.peek(name.into()))"
        );
        assert_eq!(
            php_body(&owned_adapter("sample::Source::peek", Some("String"), Some("Error"))),
            "sample::Source::peek(&self.inner, name.into())\n        .map(String::from)\n        .map_err(alef_php_err)"
        );
        assert_eq!(
            php_body(&owned_adapter("peek", None, Some("Error"))),
            "self.inner.peek(name.into())\n        .map_err(alef_php_err)"
        );
    }

    #[test]
    fn a_php_method_adapter_locks_a_mutex_held_owner_for_either_spelling_of_its_path() {
        let guard = "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)";
        let owners = ["Source".to_owned()].into_iter().collect();
        for (core_path, call) in [
            ("peek", format!("{guard}.peek(name.into())")),
            (
                "sample::Source::peek",
                format!("sample::Source::peek(&mut {guard}, name.into())"),
            ),
        ] {
            let config = ResolvedCrateConfig {
                adapters: vec![owned_adapter(core_path, None, None)],
                ..ResolvedCrateConfig::default()
            };
            let mut bodies = crate::adapters::build_adapter_bodies(&config, Language::Php).unwrap();

            crate::adapters::lock_php_receivers(&mut bodies, &config.adapters, &owners).unwrap();

            assert_eq!(bodies.get("Source.peek"), Some(&call));
        }
    }
}
