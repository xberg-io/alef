use crate::core::config::TraitBridgeConfig;

/// Return an explicit compiler error for PHP trait-bridge function generation.
pub fn gen_bridge_function(_func: &crate::core::ir::FunctionDef, _bridge_cfg: &TraitBridgeConfig) -> String {
    super::disabled_code()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_bridge_function_generation_fails_closed() {
        let function = crate::core::ir::FunctionDef {
            name: "run".to_string(),
            params: vec![crate::core::ir::ParamDef {
                name: "handler".to_string(),
                ty: crate::core::ir::TypeRef::Named("Handler".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let bridge = TraitBridgeConfig {
            trait_name: "Handler".to_string(),
            ..Default::default()
        };

        let output = gen_bridge_function(&function, &bridge);
        assert!(output.contains("compile_error!"));
        for forbidden in ["Zval", "unsafe impl Send", "unsafe impl Sync", "Arc<dyn", "Arc::new"] {
            assert!(!output.contains(forbidden), "unsafe token `{forbidden}` in: {output}");
        }
    }
}
