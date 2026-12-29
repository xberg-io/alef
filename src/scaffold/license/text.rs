//! Recognises the licence a licence file carries, so a manifest that declares another one is
//! reported. Deliberately conservative: an unrecognised text identifies nothing.

/// The SPDX family of a licence text, without the `-only` / `-or-later` suffix, which the
/// text itself does not decide.
pub(super) fn identify(text: &str) -> Option<&'static str> {
    let normalized = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let head: String = normalized.chars().take(600).collect();
    let has = |needle: &str| normalized.contains(needle);
    if has("permission is hereby granted, free of charge, to any person obtaining a copy") {
        return Some("MIT");
    }
    if head.contains("apache license") && head.contains("version 2.0") {
        return Some("Apache-2.0");
    }
    if head.contains("gnu affero general public license") {
        return Some("AGPL-3.0");
    }
    if head.contains("gnu lesser general public license") {
        return Some(if head.contains("version 3") {
            "LGPL-3.0"
        } else {
            "LGPL-2.1"
        });
    }
    if head.contains("gnu general public license") {
        return Some(if head.contains("version 3") {
            "GPL-3.0"
        } else {
            "GPL-2.0"
        });
    }
    if head.contains("mozilla public license") && head.contains("2.0") {
        return Some("MPL-2.0");
    }
    if head.contains("elastic license 2.0") {
        return Some("Elastic-2.0");
    }
    if head.contains("business source license 1.1") {
        return Some("BUSL-1.1");
    }
    if has("redistribution and use in source and binary forms") {
        return Some(if has("neither the name of") {
            "BSD-3-Clause"
        } else {
            "BSD-2-Clause"
        });
    }
    if has("permission to use, copy, modify, and/or distribute this software for any purpose") {
        return Some("ISC");
    }
    None
}
