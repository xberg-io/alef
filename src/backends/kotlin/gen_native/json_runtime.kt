/** A JSON number as written, so that no 64-bit value is rounded. */
private class AlefNumber(val text: String)

private fun alefWrite(value: Any?): String = buildString { alefAppend(this, value) }

private fun alefAppend(out: StringBuilder, value: Any?) {
    when (value) {
        null -> out.append("null")
        is AlefNumber -> out.append(value.text)
        is Boolean, is Byte, is Short, is Int, is Long -> out.append(value.toString())
        is Float -> out.append(if (value.isFinite()) value.toString() else "null")
        is Double -> out.append(if (value.isFinite()) value.toString() else "null")
        is Map<*, *> -> {
            out.append('{')
            value.entries.forEachIndexed { index, entry ->
                if (index > 0) out.append(',')
                alefAppendString(out, entry.key.toString())
                out.append(':')
                alefAppend(out, entry.value)
            }
            out.append('}')
        }
        is List<*> -> {
            out.append('[')
            value.forEachIndexed { index, item ->
                if (index > 0) out.append(',')
                alefAppend(out, item)
            }
            out.append(']')
        }
        else -> alefAppendString(out, value.toString())
    }
}

private fun alefAppendString(out: StringBuilder, text: String) {
    out.append('"')
    for (c in text) {
        when {
            c == '"' -> out.append("\\\"")
            c == '\\' -> out.append("\\\\")
            c < ' ' -> out.append("\\u").append(c.code.toString(16).padStart(4, '0'))
            else -> out.append(c)
        }
    }
    out.append('"')
}

private class AlefParser(private val text: String) {
    private var at = 0

    fun document(): Any? {
        val value = value()
        skip()
        require(at == text.length) { "trailing JSON at $at" }
        return value
    }

    private fun skip() {
        while (at < text.length && text[at].isWhitespace()) at++
    }

    private fun peek(): Char {
        skip()
        require(at < text.length) { "unexpected end of JSON" }
        return text[at]
    }

    private fun expect(c: Char) {
        require(peek() == c) { "expected $c at $at" }
        at++
    }

    private fun value(): Any? = when (peek()) {
        '{' -> map()
        '[' -> list()
        '"' -> string()
        't' -> word("true", true)
        'f' -> word("false", false)
        'n' -> word("null", null)
        else -> number()
    }

    private fun word(word: String, value: Any?): Any? {
        require(text.startsWith(word, at)) { "bad JSON at $at" }
        at += word.length
        return value
    }

    private fun number(): AlefNumber {
        val start = at
        while (at < text.length && text[at] in "+-.eE0123456789") at++
        require(at > start) { "bad JSON at $at" }
        return AlefNumber(text.substring(start, at))
    }

    private fun map(): Map<String, Any?> {
        val out = LinkedHashMap<String, Any?>()
        expect('{')
        if (peek() == '}') {
            at++
            return out
        }
        while (true) {
            require(peek() == '"') { "expected a key at $at" }
            val key = string()
            expect(':')
            out[key] = value()
            if (peek() != ',') break
            at++
        }
        expect('}')
        return out
    }

    private fun list(): List<Any?> {
        val out = ArrayList<Any?>()
        expect('[')
        if (peek() == ']') {
            at++
            return out
        }
        while (true) {
            out.add(value())
            if (peek() != ',') break
            at++
        }
        expect(']')
        return out
    }

    private fun string(): String {
        at++
        val out = StringBuilder()
        while (true) {
            val c = text[at++]
            if (c == '"') return out.toString()
            if (c != '\\') {
                out.append(c)
                continue
            }
            when (val escaped = text[at++]) {
                'n' -> out.append('\n')
                't' -> out.append('\t')
                'r' -> out.append('\r')
                'b' -> out.append('\b')
                'f' -> out.append(12.toChar())
                'u' -> {
                    out.append(text.substring(at, at + 4).toInt(16).toChar())
                    at += 4
                }
                else -> out.append(escaped)
            }
        }
    }
}

private fun alefParse(text: String): Any? = AlefParser(text).document()

private fun alefMap(value: Any?): Map<*, *> = value as Map<*, *>

private fun alefList(value: Any?): List<*> = value as List<*>

private fun alefNumber(value: Any?): String = (value as AlefNumber).text

private fun alefDouble(value: Any?): Double = if (value == null) Double.NaN else alefNumber(value).toDouble()
