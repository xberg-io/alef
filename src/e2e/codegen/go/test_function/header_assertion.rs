//! Response header assertions of the generated Go HTTP tests.

use crate::e2e::escape::go_string_literal;
use std::fmt::Write as FmtWrite;

pub(super) fn render(out: &mut String, name: &str, expected: &str) {
    if name.eq_ignore_ascii_case("connection") {
        return;
    }
    let escaped_name = go_string_literal(name);
    // Go's client moves the framing headers out of `resp.Header`. ~keep
    let (values, moved) = match name.to_ascii_lowercase().as_str() {
        "transfer-encoding" => ("resp.TransferEncoding".to_string(), true),
        "trailer" => {
            let _ = writeln!(out, "\tvar trailerNames []string");
            let _ = writeln!(out, "\tfor _, name := range resp.Header.Values({escaped_name}) {{");
            let _ = writeln!(out, "\t\ttrailerNames = append(trailerNames, strings.ToLower(name))");
            let _ = writeln!(out, "\t}}");
            let _ = writeln!(out, "\tfor name := range resp.Trailer {{");
            let _ = writeln!(out, "\t\ttrailerNames = append(trailerNames, strings.ToLower(name))");
            let _ = writeln!(out, "\t}}");
            let _ = writeln!(out, "\tslices.Sort(trailerNames)");
            ("trailerNames".to_string(), true)
        }
        _ => (format!("resp.Header.Values({escaped_name})"), false),
    };
    let decoded = name
        .eq_ignore_ascii_case("content-encoding")
        .then_some("resp.Uncompressed");
    if let Some((condition, want)) = header_token_check(&values, decoded, expected) {
        let _ = writeln!(out, "\tif {condition} {{");
        let _ = writeln!(
            out,
            "\t\tt.Fatalf(\"header %s: got %q want {want}\", {escaped_name}, {values})"
        );
        let _ = writeln!(out, "\t}}");
        return;
    }
    let (actual, wanted) = if moved {
        (format!("strings.Join({values}, \", \")"), expected.to_ascii_lowercase())
    } else {
        (format!("resp.Header.Get({escaped_name})"), expected.to_string())
    };
    let escaped_value = go_string_literal(&wanted);
    let _ = writeln!(out, "\tif !strings.Contains({actual}, {escaped_value}) {{");
    let _ = writeln!(
        out,
        "\t\tt.Fatalf(\"header %s mismatch: got %q want to contain %q\", {escaped_name}, {actual}, {escaped_value})"
    );
    let _ = writeln!(out, "\t}}");
}

/// The failure condition and wanted value of a header token, or `None` for an exact expectation.
/// `decoded` holds when the client removed the header while decoding the body.
fn header_token_check(values: &str, decoded: Option<&str>, expected: &str) -> Option<(String, &'static str)> {
    match expected {
        "<<absent>>" => {
            let or_decoded = decoded.map(|flag| format!(" || {flag}")).unwrap_or_default();
            Some((format!("len({values}) != 0{or_decoded}"), "none"))
        }
        "<<present>>" => {
            let and_kept = decoded.map(|flag| format!(" && !{flag}")).unwrap_or_default();
            Some((format!("len({values}) == 0{and_kept}"), "a value"))
        }
        "<<uuid>>" => Some((
            format!(
                "!regexp.MustCompile(`(?i)^[0-9a-f]{{8}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{12}}$`)\
                 .MatchString(strings.Join({values}, \", \"))"
            ),
            "a UUID",
        )),
        _ => None,
    }
}
