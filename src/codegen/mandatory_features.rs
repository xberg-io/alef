//! Cargo cannot switch off a feature the binding's dependency line on the core crate names, so a
//! wrapper gate that asks only for the wrapper's forwarding feature drops items the core still has.
//! Each such gate is widened to the targets whose dependency line enables the feature.

use crate::codegen::cfg::expand_configured_features;
use crate::core::config::{FfiTargetDepOverride, Language, ResolvedCrateConfig};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Rewrite the `feature = "..."` predicates of the `cfg` attributes in a generated binding; the code of
/// a language without a Magnus, Rustler, PyO3 or NAPI crate is returned unchanged.
pub(crate) fn widen_feature_gates(code: &str, config: &ResolvedCrateConfig, lang: Language) -> String {
    let predicates = mandatory_predicates(config, lang);
    if predicates.is_empty() {
        return code.to_string();
    }
    let lines: Vec<String> = code
        .split('\n')
        .map(|line| {
            if !["cfg(", "cfg!(", "cfg_attr("].iter().any(|cfg| line.contains(cfg)) {
                return line.to_string();
            }
            predicates.iter().fold(line.to_string(), |line, (feature, predicate)| {
                line.replace(&format!("feature = \"{feature}\""), predicate)
            })
        })
        .collect();
    lines.join("\n")
}

/// The replacement predicate of every feature some dependency line enables.
fn mandatory_predicates(config: &ResolvedCrateConfig, lang: Language) -> BTreeMap<String, String> {
    let (overrides, excluded): (&[FfiTargetDepOverride], &[String]) = match lang {
        Language::Elixir => config
            .elixir
            .as_ref()
            .map_or((&[], &[]), |c| (&c.target_dep_overrides, &c.excluded_default_features)),
        Language::Ruby => config
            .ruby
            .as_ref()
            .map_or((&[], &[]), |c| (&c.target_dep_overrides, &c.excluded_default_features)),
        Language::Python => config
            .python
            .as_ref()
            .map_or((&[], &[]), |c| (&c.target_dep_overrides, &[])),
        Language::Node => config
            .node
            .as_ref()
            .map_or((&[], &[]), |c| (&c.target_dep_overrides, &c.excluded_default_features)),
        _ => return BTreeMap::new(),
    };
    let core_defaults = crate::scaffold::core_feature_closure(config, &[]).1;
    let enabled = |requested: Vec<String>, default_features: bool| -> BTreeSet<String> {
        let mut requested = requested;
        if default_features {
            requested.extend(core_defaults.iter().cloned());
        }
        expand_configured_features(config, &requested).into_iter().collect()
    };

    let excluded: HashSet<&str> = excluded.iter().map(String::as_str).collect();
    let base = config
        .features_for_language(lang)
        .iter()
        .filter(|feature| !excluded.contains(feature.as_str()))
        .cloned()
        .collect();
    let mut targets: Vec<(Option<&str>, BTreeSet<String>)> = vec![(None, enabled(base, true))];
    targets.extend(overrides.iter().map(|target| {
        let features = enabled(target.features.clone(), target.default_features);
        (Some(target.cfg.as_str()), features)
    }));

    let cfgs: Vec<&str> = overrides.iter().map(|target| target.cfg.as_str()).collect();
    let base_target = match cfgs.as_slice() {
        [cfg] => format!("not({cfg})"),
        _ => format!("not(any({}))", cfgs.join(", ")),
    };

    let features: BTreeSet<&String> = targets.iter().flat_map(|(_, features)| features).collect();
    features
        .into_iter()
        .map(|feature| {
            let on: Vec<&str> = targets
                .iter()
                .filter(|(_, features)| features.contains(feature))
                .map(|(cfg, _)| cfg.unwrap_or(&base_target))
                .collect();
            let predicate = if on.len() == targets.len() {
                "all()".to_string()
            } else {
                format!("any(feature = \"{feature}\", {})", on.join(", "))
            };
            (feature.clone(), predicate)
        })
        .collect()
}
