//! Fails generation for the `&mut` parameters whose writes a binding would drop.
//!
//! The PyO3 and NAPI backends reject their own, because they also know which bodies they stub.

use super::{is_mut_copied_param, is_mut_dto_param, is_writeback_param, reject_unsupported_writeback};
use crate::backends::ffi::type_map::is_fieldless;
use crate::core::config::{AdapterPattern, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, TypeDef, TypeRef};
use ahash::AHashSet;

/// What a binding does with a `&mut` DTO, and which methods it emits that could borrow mutably.
pub struct Binding {
    language: &'static str,
    /// The `[crates.<key>]` table holding the binding's `exclude_functions`.
    config_key: &'static str,
    writes: Writes,
    opaque_methods: bool,
    opaque_statics: bool,
    dto_methods: bool,
    dto_statics: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Writes {
    /// A unit function with one required `&mut` DTO returns the updated value.
    Returned,
    /// Nothing comes back to the caller.
    Dropped,
    /// The C ABI: the caller holds the handle the core mutates, but a list crosses as JSON text.
    Handle,
}

macro_rules! binding {
    ($name:ident, $language:literal, $key:literal, $writes:ident, $om:literal, $os:literal, $dm:literal, $ds:literal) => {
        pub const $name: Binding = Binding {
            language: $language,
            config_key: $key,
            writes: Writes::$writes,
            opaque_methods: $om,
            opaque_statics: $os,
            dto_methods: $dm,
            dto_statics: $ds,
        };
    };
}

//       name            language     config key        writes    opaque, static, DTO, static
binding!(CSHARP, "C#", "csharp", Dropped, true, true, true, true);
binding!(DART, "Dart", "dart", Returned, true, true, false, false);
binding!(ELIXIR, "Elixir", "elixir", Dropped, true, true, true, true);
binding!(FFI, "C", "ffi", Handle, true, true, true, true);
binding!(GO, "Go", "go", Returned, true, true, true, true);
binding!(JAVA, "Java", "java", Returned, true, true, false, false);
binding!(JNI, "JNI", "jni", Dropped, true, false, true, false);
binding!(KOTLIN, "Kotlin", "kotlin", Returned, true, false, false, false);
binding!(
    KOTLIN_ANDROID,
    "Kotlin Android",
    "kotlin_android",
    Dropped,
    true,
    false,
    true,
    false
);
binding!(PHP, "PHP", "php", Returned, true, false, false, false);
binding!(R, "R", "r", Dropped, false, false, false, false);
binding!(RUBY, "Ruby", "ruby", Dropped, true, false, true, false);
binding!(SWIFT, "Swift", "swift", Returned, true, false, true, false);
binding!(WASM, "WebAssembly", "wasm", Dropped, true, true, true, true);
binding!(ZIG, "Zig", "zig", Dropped, true, true, false, false);

impl Binding {
    /// Fail for the first item the binding emits whose writes through `&mut` its caller never sees.
    pub fn reject_dropped_writes(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
        excluded_function: impl Fn(&str) -> bool,
        excluded_type: impl Fn(&str) -> bool,
    ) -> anyhow::Result<()> {
        self.reject_dropped_writes_among(api, config, excluded_function, excluded_type, |_| false)
    }

    /// [`Self::reject_dropped_writes`] for a binding that also omits the methods `omitted` names.
    pub fn reject_dropped_writes_among(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
        excluded_function: impl Fn(&str) -> bool,
        excluded_type: impl Fn(&str) -> bool,
        omitted: impl Fn(&str) -> bool,
    ) -> anyhow::Result<()> {
        for func in api.functions.iter().filter(|f| !excluded_function(&f.name)) {
            self.reject_function(api, config, func, &excluded_type)?;
        }
        for typ in api
            .types
            .iter()
            .filter(|t| !t.is_trait && !t.binding_excluded && !excluded_type(&t.name))
        {
            for method in typ.methods.iter().filter(|m| !omitted(&m.name)) {
                let emitted = match (typ.is_opaque, method.is_static) {
                    (true, false) => self.opaque_methods,
                    (true, true) => self.opaque_statics,
                    (false, false) => self.dto_methods,
                    (false, true) => self.dto_statics,
                };
                if emitted {
                    self.reject_method(api, config, typ, method, &excluded_type)?;
                }
            }
        }
        Ok(())
    }

    /// Fail when `func`, which the binding emits, drops writes through `&mut`.
    pub fn reject_function(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
        func: &FunctionDef,
        excluded_type: impl Fn(&str) -> bool,
    ) -> anyhow::Result<()> {
        if func.binding_excluded
            || func.sanitized
            || !func.params.iter().any(|p| p.is_mut)
            || func.params.iter().any(|p| is_excluded(p, &excluded_type))
        {
            return Ok(());
        }
        let dtos = dto_names(api, config);
        let others = handle_names(api, config, &dtos);
        let discriminants = fieldless_enum_names(api);
        let first_dto = func.params.iter().find(|p| is_dto(p, &dtos, &others));
        let written_back = match first_dto {
            Some(first) if self.writes == Writes::Returned => {
                reject_unsupported_writeback(&func.name, &func.params, &func.return_type, &others)?;
                Some(first).filter(|p| is_writeback_param(p, &others))
            }
            _ => None,
        };
        let dropped = func.params.iter().find(|p| {
            self.drops(p, &dtos, &others, &discriminants, &excluded_type)
                && written_back.is_none_or(|back| back.name != p.name)
        });
        match dropped {
            Some(param) => Err(self.error(
                &func.name,
                param,
                &format!("list it in `[crates.{}] exclude_functions`", self.config_key),
            )),
            None => Ok(()),
        }
    }

    /// Fail when `method` of `typ`, which the binding emits, drops writes through `&mut`.
    pub fn reject_method(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
        typ: &TypeDef,
        method: &MethodDef,
        excluded_type: impl Fn(&str) -> bool,
    ) -> anyhow::Result<()> {
        let item = format!("{}.{}", typ.name, method.name);
        if method.binding_excluded
            || method.sanitized
            || !method.params.iter().any(|p| p.is_mut)
            || method.params.iter().any(|p| is_excluded(p, &excluded_type))
            || self.body_is_an_adapters(config, typ, method)
        {
            return Ok(());
        }
        let dtos = dto_names(api, config);
        let others = handle_names(api, config, &dtos);
        let discriminants = fieldless_enum_names(api);
        match method
            .params
            .iter()
            .find(|p| self.drops(p, &dtos, &others, &discriminants, &excluded_type))
        {
            Some(param) => Err(self.error(&item, param, "exclude the method with `[crates.exclude] methods`")),
            None => Ok(()),
        }
    }

    fn drops(
        &self,
        param: &ParamDef,
        dtos: &AHashSet<String>,
        others: &AHashSet<String>,
        discriminants: &AHashSet<String>,
        excluded_type: &impl Fn(&str) -> bool,
    ) -> bool {
        if is_excluded(param, excluded_type) {
            return false;
        }
        // The C ABI passes a handle for a single DTO, so only a list of them, or a fieldless enum
        // passed as its discriminant, is a copy. ~keep
        is_mut_copied_param(param)
            || is_dto(param, dtos, others)
                && (self.writes != Writes::Handle
                    || matches!(param.ty, TypeRef::Vec(_))
                    || element_name(param).is_some_and(|name| discriminants.contains(name)))
    }

    /// Whether the emitted method runs an adapter's body instead of passing its parameters on.
    fn body_is_an_adapters(&self, config: &ResolvedCrateConfig, typ: &TypeDef, method: &MethodDef) -> bool {
        // These bindings substitute any adapter's body; the others only a streaming one. ~keep
        let any_pattern = matches!(self.config_key, "php" | "elixir" | "wasm");
        config.adapters.iter().any(|adapter| {
            (any_pattern || matches!(adapter.pattern, AdapterPattern::Streaming))
                && adapter.owner_type.as_deref() == Some(typ.name.as_str())
                && adapter.name == method.name
        })
    }

    fn error(&self, item: &str, param: &ParamDef, alternative: &str) -> anyhow::Error {
        anyhow::anyhow!(
            "`{item}` takes a `&mut` parameter (`{}`) that the {} binding cannot write back. Change the core \
             signature to take the value by move and return it, or {alternative}.",
            param.name,
            self.language,
        )
    }
}

fn element_name(param: &ParamDef) -> Option<&str> {
    let element = match &param.ty {
        TypeRef::Vec(inner) | TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    match element {
        TypeRef::Named(name) => Some(name),
        _ => None,
    }
}

fn is_dto(param: &ParamDef, dtos: &AHashSet<String>, others: &AHashSet<String>) -> bool {
    is_mut_dto_param(param, others) && element_name(param).is_some_and(|name| dtos.contains(name))
}

fn is_excluded(param: &ParamDef, excluded_type: &impl Fn(&str) -> bool) -> bool {
    element_name(param).is_some_and(excluded_type)
}

/// The types a host holds by value: not opaque handles, traits or trait-bridge handles.
fn dto_names(api: &ApiSurface, config: &ResolvedCrateConfig) -> AHashSet<String> {
    let mut names: AHashSet<String> = api
        .types
        .iter()
        .filter(|typ| !typ.is_opaque && !typ.is_trait)
        .map(|typ| typ.name.clone())
        .chain(api.enums.iter().map(|item| item.name.clone()))
        .collect();
    for name in configured_handles(config) {
        names.remove(name);
    }
    names
}

/// The handles configuration declares, which `api.types` need not hold.
fn configured_handles(config: &ResolvedCrateConfig) -> impl Iterator<Item = &String> {
    let aliases = config
        .trait_bridges
        .iter()
        .filter_map(|bridge| bridge.type_alias.as_ref());
    aliases.chain(config.opaque_types.keys())
}

/// The named types that are not DTOs, so a `&mut` of one is no write to hand back.
fn handle_names(api: &ApiSurface, config: &ResolvedCrateConfig, dtos: &AHashSet<String>) -> AHashSet<String> {
    api.types
        .iter()
        .map(|typ| &typ.name)
        .filter(|name| !dtos.contains(*name))
        .chain(configured_handles(config))
        .cloned()
        .collect()
}

fn fieldless_enum_names(api: &ApiSurface) -> AHashSet<String> {
    api.enums
        .iter()
        .filter(|item| is_fieldless(item))
        .map(|item| item.name.clone())
        .collect()
}
