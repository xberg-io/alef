//! Recognises the licence a licence file carries, so a manifest that declares another one is
//! reported. Deliberately conservative: an unrecognised text identifies nothing.

/// Characters that hold a licence's title, when it has one.
const TITLE_CHARS: usize = 600;
/// Characters that hold a permissive licence's grant and conditions after its copyright lines.
const BODY_CHARS: usize = 2000;

/// The SPDX family of a licence text, without the `-only` / `-or-later` suffix, which the
/// text itself does not decide. Only the head is read: what follows may be other projects'
/// licences.
pub(super) fn identify(text: &str) -> Option<&'static str> {
    let normalized = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let head: String = normalized.chars().take(TITLE_CHARS).collect();
    titled(&head).or_else(|| permissive(&normalized.chars().take(BODY_CHARS).collect::<String>()))
}

fn titled(head: &str) -> Option<&'static str> {
    let version_3 = head.contains("version 3");
    if head.contains("apache license") && head.contains("version 2.0") {
        Some("Apache-2.0")
    } else if head.contains("gnu affero general public license") {
        Some("AGPL-3.0")
    } else if head.contains("gnu lesser general public license") {
        Some(if version_3 { "LGPL-3.0" } else { "LGPL-2.1" })
    } else if head.contains("gnu general public license") {
        Some(if version_3 { "GPL-3.0" } else { "GPL-2.0" })
    } else if head.contains("mozilla public license") && head.contains("2.0") {
        Some("MPL-2.0")
    } else if head.contains("elastic license 2.0") {
        Some("Elastic-2.0")
    } else if head.contains("business source license 1.1") {
        Some("BUSL-1.1")
    } else {
        None
    }
}

/// The grant that comes first wins, so an appended third-party licence does not decide.
fn permissive(body: &str) -> Option<&'static str> {
    const GRANTS: [(&str, &str); 3] = [
        (
            "permission is hereby granted, free of charge, to any person obtaining a copy",
            "MIT",
        ),
        ("redistribution and use in source and binary forms", "BSD-2-Clause"),
        (
            "permission to use, copy, modify, and/or distribute this software for any purpose",
            "ISC",
        ),
    ];
    let (at, id) = GRANTS
        .iter()
        .filter_map(|(phrase, id)| body.find(phrase).map(|at| (at, *id)))
        .min()?;
    // The third clause is worded "neither the name of" or "the names of ... may not". ~keep
    let endorsement = body[at..].contains("endorse or promote") || body[at..].contains("neither the name of");
    Some(if id == "BSD-2-Clause" && endorsement {
        "BSD-3-Clause"
    } else {
        id
    })
}
