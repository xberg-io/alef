/// Writes the numbers a Kotlin `Long` cannot hold, so that a large one does not lose the typed
/// error class. A value stops at `Long.MAX_VALUE`. A map key keeps its 64 bits, and reads as a
/// negative `Long`, so that two large keys stay two entries.
struct JniLongFormatter<'a> {
    in_key: bool,
    lowered: &'a mut bool,
}

impl serde_json::ser::Formatter for JniLongFormatter<'_> {
    fn begin_object_key<W: ?Sized + std::io::Write>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()> {
        self.in_key = true;
        if first { Ok(()) } else { writer.write_all(b",") }
    }

    fn end_object_key<W: ?Sized + std::io::Write>(&mut self, _writer: &mut W) -> std::io::Result<()> {
        self.in_key = false;
        Ok(())
    }

    fn write_u64<W: ?Sized + std::io::Write>(&mut self, writer: &mut W, value: u64) -> std::io::Result<()> {
        if i64::try_from(value).is_ok() {
            return write!(writer, "{value}");
        }
        *self.lowered = true;
        let long = if self.in_key {
            i64::from_ne_bytes(value.to_ne_bytes())
        } else {
            i64::MAX
        };
        write!(writer, "{long}")
    }

    /// A number `serde_json` holds as text, under its `arbitrary_precision` feature.
    fn write_number_str<W: ?Sized + std::io::Write>(&mut self, writer: &mut W, value: &str) -> std::io::Result<()> {
        match value.parse::<u64>() {
            Ok(number) => self.write_u64(writer, number),
            Err(_) => writer.write_all(value.as_bytes()),
        }
    }
}

/// `value` as JSON whose numbers fit the Kotlin types that read it.
fn jni_long_value<T: serde::Serialize + ?Sized>(value: &T) -> serde_json::Result<serde_json::Value> {
    let mut json = Vec::new();
    let mut lowered = false;
    let formatter = JniLongFormatter {
        in_key: false,
        lowered: &mut lowered,
    };
    serde::Serialize::serialize(value, &mut serde_json::Serializer::with_formatter(&mut json, formatter))?;
    if lowered {
        serde_json::from_slice(&json)
    } else {
        serde_json::to_value(value)
    }
}
