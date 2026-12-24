//! What a bridged method decides from its parameters before converting them.

use super::*;

impl NapiBridgeGenerator {
    /// Statements that fail the call before its arguments are converted when a `u64`/`usize`
    /// argument cannot be handed to JavaScript.
    pub(super) fn wide_int_guard(&self, method: &MethodDef, spec: &TraitBridgeSpec) -> String {
        let failure = if method.error_type.is_some() {
            let error = spec.make_error(&format!(
                "format!(\"Plugin '{{}}' method '{}' cannot pass an argument: {{}}\", self.cached_name, e)",
                method.name
            ));
            format!("return Err({error});")
        } else {
            let value = if matches!(method.return_type, TypeRef::Unit) {
                ""
            } else {
                " Default::default()"
            };
            format!(
                "tracing::warn!(method = \"{}\", error = %e, \"argument cannot be passed to the host; returning default\");\n    return{value};",
                method.name
            )
        };
        crate::backends::napi::wide_ints::check_params(&method.params)
            .into_iter()
            .map(|check| format!("if let Err(e) = {check} {{\n    {failure}\n}}\n"))
            .collect()
    }

    /// A `Unit`-returning method with exactly one `&mut` param of a native-marshalled struct
    /// type is the `PostProcessor::process`-shape write-back case: the host mutates its own copy
    /// and returns it (or nothing, to mean "unchanged"), instead of the bridge silently
    /// discarding whatever the JS side returned.
    pub(super) fn writeback_param<'a>(&self, method: &'a MethodDef, spec: &TraitBridgeSpec) -> Option<&'a ParamDef> {
        if !matches!(method.return_type, TypeRef::Unit) {
            return None;
        }
        let mut candidates = method
            .params
            .iter()
            .filter(|p| p.is_mut && matches!(&p.ty, TypeRef::Named(n) if self.struct_param_types.contains(n)));
        let first = candidates.next()?;
        if candidates.next().is_some() {
            let message = format!(
                "{}::{} has more than one `&mut` native-marshalled-struct param; the napi trait \
                 bridge can only write back a single param per call",
                spec.trait_def.name, method.name
            );
            let mut conflicts = self.writeback_conflicts.borrow_mut();
            if !conflicts.contains(&message) {
                conflicts.push(message);
            }
        }
        Some(first)
    }
}
