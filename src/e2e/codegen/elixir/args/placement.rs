//! Arguments of a call whose facade function is known from the IR.

use super::{ArgEmitContext, json_to_elixir, match_unit_enum_atom};
use crate::core::config::ResolvedCrateConfig;
use heck::ToSnakeCase;

/// Where each argument goes in a call of a known facade function: the parameters before the
/// keyword list positionally, in order, and the rest by name.
pub(super) struct Placement {
    shape: crate::backends::rustler::ElixirParamShape,
    params: Vec<String>,
    keywords: bool,
    positional: Vec<String>,
    keyword: Vec<String>,
    /// Positional parameters without a value so far, passed as `nil` if a later one follows.
    omitted: usize,
}

impl Placement {
    pub(super) fn new(
        function: &crate::core::ir::FunctionDef,
        type_defs: &[crate::core::ir::TypeDef],
        config: &ResolvedCrateConfig,
    ) -> Self {
        let shape = crate::backends::rustler::elixir_param_shape(&function.params, type_defs);
        // A bridged parameter keeps the facade positional. ~keep
        let keywords = shape.use_keyword_opts && !crate::backends::rustler::has_bridge_param(&function.params, config);
        Self {
            shape,
            params: function.params.iter().map(|param| param.name.clone()).collect(),
            keywords,
            positional: Vec::new(),
            keyword: Vec::new(),
            omitted: 0,
        }
    }

    /// Place what argument `index`, named `arg_name`, rendered: nothing when it has no value.
    pub(super) fn place(&mut self, index: usize, arg_name: &str, rendered: Vec<String>) {
        let position = self.params.iter().position(|name| name == arg_name).unwrap_or(index);
        if self.keywords && position >= self.shape.required_count {
            let name = self.shape.names.get(position).map_or(arg_name, String::as_str);
            self.keyword
                .extend(rendered.into_iter().map(|part| format!("{name}: {part}")));
        } else if rendered.is_empty() {
            if self.keywords {
                self.positional.push("nil".to_string());
            } else {
                self.omitted += 1;
            }
        } else {
            let omitted = std::mem::take(&mut self.omitted);
            self.positional.extend(std::iter::repeat_n("nil".to_string(), omitted));
            self.positional.extend(rendered);
        }
    }

    pub(super) fn finish(mut self) -> String {
        self.positional.append(&mut self.keyword);
        self.positional.join(", ")
    }
}

/// A unit enum argument as the atom its NIF decoder takes. A list of them stays the wire names,
/// which the facade passes through `Jason.encode!` for the core to deserialize, unless the enum is
/// serde-tagged: the facade first maps such a list through `encode_<enum>/1`, which takes atoms.
pub(super) fn unit_enum_argument(
    arg: &crate::e2e::config::ArgMapping,
    v: &serde_json::Value,
    ctx: &ArgEmitContext<'_>,
) -> Option<String> {
    use crate::core::ir::TypeRef;
    fn named(ty: &TypeRef) -> Option<&str> {
        match ty {
            TypeRef::Named(name) => Some(name),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => named(inner),
            _ => None,
        }
    }
    let declared = ctx
        .facade
        .and_then(|function| function.params.iter().find(|param| param.name == arg.name))
        .and_then(|param| named(&param.ty));
    let type_name = declared.or(arg.element_type.as_deref())?;
    let enum_def = ctx
        .enums
        .iter()
        .find(|def| def.name == type_name && def.variants.iter().all(|variant| variant.fields.is_empty()))?;
    let atom = |value: &serde_json::Value| {
        let text = value.as_str()?;
        Some(match_unit_enum_atom(value, enum_def).unwrap_or_else(|| format!(":{}", text.to_snake_case())))
    };
    match v {
        serde_json::Value::Array(items) if enum_def.serde_tag.is_some() => {
            let atoms = items.iter().map(atom).collect::<Option<Vec<_>>>()?;
            Some(format!("[{}]", atoms.join(", ")))
        }
        serde_json::Value::Array(items) => items
            .iter()
            .all(serde_json::Value::is_string)
            .then(|| json_to_elixir(v)),
        _ => atom(v),
    }
}
