/// FRB's unsigned scalar writer otherwise truncates BigInt with toSigned(64).
/// Guard the shared writer boundary as well as the facade, including raw calls and callbacks.
pub(super) fn check_unsigned_before_encoding(source: &str) -> String {
    let rewritten = source.replace(
        "serializer.buffer.putBigUint64(self);",
        "serializer.buffer.putBigUint64(_alefCheckU64BeforeEncode(self));",
    );
    let has_unsigned_writer = rewritten.contains("putBigUint64(_alefCheckU64BeforeEncode(self))");
    let rewritten = if has_unsigned_writer {
        super::callback_errors::catch_callback_serialization(&rewritten)
    } else {
        rewritten
    };
    if !source.contains("serializer.buffer.putBigUint64(self);")
        || source.contains("BigInt _alefCheckU64BeforeEncode(BigInt value)")
    {
        return rewritten;
    }
    let rewritten = name_encoded_values(&rewritten);
    let helper = crate::backends::dart::template_env::render("dart_u64_codec_guard.jinja", crate::alef_context! {});
    format!("{rewritten}\n{helper}")
}

/// FRB's generated encoders pass each argument and field to the writer anonymously. Check it at the
/// call, where its name is still known, so a raw bridge call reports which value was out of range.
fn name_encoded_values(source: &str) -> String {
    static ENCODE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"sse_encode_((?:list_opt_box_autoadd_|opt_box_autoadd_)?(?:u_64|usize))\((self\.)?([A-Za-z_]\w*), serializer\)")
            .expect("valid encoder pattern")
    });
    ENCODE
        .replace_all(source, |found: &regex::Captures<'_>| {
            let (writer, owner, name) = (&found[1], found.get(2).map_or("", |m| m.as_str()), &found[3]);
            // A list element or a writer's own value has no name a caller would know.
            if owner.is_empty() && matches!(name, "self" | "item") {
                return found[0].to_string();
            }
            let check = if writer.starts_with("list_") {
                "_alefCheckNamedU64List"
            } else if writer.starts_with("opt_") {
                "_alefCheckNamedOptionalU64"
            } else {
                "_alefCheckNamedU64"
            };
            format!("sse_encode_{writer}({check}({owner}{name}, '{name}'), serializer)")
        })
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_unsigned_encoder_guards_are_complete_and_idempotent() {
        let unsigned = "void sse_encode_usize(BigInt self, SseSerializer serializer) {\n    serializer.buffer.putBigUint64(self);\n}\n";
        let signed =
            "void sse_encode_i_64(PlatformInt64 self, SseSerializer serializer) { serializer.buffer.putInt64(self); }";
        let source = format!("{unsigned}{unsigned}{signed}");
        let guarded = check_unsigned_before_encoding(&source);
        assert_eq!(
            guarded.matches("putBigUint64(_alefCheckU64BeforeEncode(self))").count(),
            2
        );
        assert!(guarded.contains("value.isNegative || value.bitLength > 64"));
        assert!(guarded.contains(signed));
        assert_eq!(check_unsigned_before_encoding(&guarded), guarded);
        assert_eq!(check_unsigned_before_encoding(signed), signed);
    }

    #[test]
    fn should_name_the_argument_or_field_when_a_raw_call_encodes_a_u64() {
        let source = "serializer.buffer.putBigUint64(self);\n\
            sse_encode_u_64(wide, serializer);\n\
            sse_encode_u_64(self.maxBytes, serializer);\n\
            sse_encode_u_64(self, serializer);\n\
            sse_encode_u_64(item, serializer);\n\
            sse_encode_opt_box_autoadd_u_64(self.limit, serializer);\n\
            sse_encode_opt_box_autoadd_usize(count, serializer);\n\
            sse_encode_list_opt_box_autoadd_u_64(sizes, serializer);\n";
        let guarded = check_unsigned_before_encoding(source);
        assert!(guarded.contains("sse_encode_u_64(_alefCheckNamedU64(wide, 'wide'), serializer);"));
        assert!(guarded.contains("sse_encode_u_64(_alefCheckNamedU64(self.maxBytes, 'maxBytes'), serializer);"));
        assert!(guarded.contains("sse_encode_u_64(self, serializer);"));
        assert!(guarded.contains("sse_encode_u_64(item, serializer);"));
        assert!(guarded.contains("u_64(_alefCheckNamedOptionalU64(self.limit, 'limit'), serializer);"));
        assert!(guarded.contains("usize(_alefCheckNamedOptionalU64(count, 'count'), serializer);"));
        assert!(guarded.contains("u_64(_alefCheckNamedU64List(sizes, 'sizes'), serializer);"));
        assert_eq!(check_unsigned_before_encoding(&guarded), guarded);
    }
}
