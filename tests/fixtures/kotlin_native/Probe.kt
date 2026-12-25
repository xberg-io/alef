import unconfigured.alef.Beside
import unconfigured.alef.Boxed
import unconfigured.alef.Counter
import unconfigured.alef.Inline
import unconfigured.alef.Outer
import unconfigured.alef.Pace
import unconfigured.alef.SampleCore as api
import unconfigured.alef.Settings
import unconfigured.alef.Shelf
import unconfigured.alef.Sparse
import unconfigured.alef.add
import unconfigured.alef.checkedTake
import unconfigured.alef.count
import unconfigured.alef.doubled
import unconfigured.alef.labelled
import unconfigured.alef.new
import unconfigured.alef.nonzero
import unconfigured.alef.plus
import unconfigured.alef.preset
import unconfigured.alef.Tone

private var checks = 0

private fun check(actual: Any?, expected: Any?) {
    checks++
    if (actual != expected) error("check $checks: expected $expected, got $actual")
}

private fun throws(call: () -> Unit) {
    check(runCatching(call).isFailure, true)
}

fun main() {
    // Unsigned values keep their bits in the signed Kotlin types.
    check(api.echoU8(-1), (-1).toByte())
    check(api.echoU16(-2), (-2).toShort())
    check(api.echoU32(-3), -3)
    check(api.echoU64(-4L), -4L)
    check(api.echoUsize(1L shl 40), 1L shl 40)
    check(api.echoI8(-5), (-5).toByte())
    check(api.echoI64(Long.MIN_VALUE), Long.MIN_VALUE)
    check(api.echoIsize(-6L), -6L)
    check(api.echoF32(1.5f), 1.5f)
    check(api.invert(true), false)
    check(api.invert(false), true)

    // Absent and zero stay different.
    check(api.maybeU8(null), null)
    check(api.maybeU8(0), 0.toByte())
    check(api.maybeU16(null), null)
    check(api.maybeU16(0), 0.toShort())
    check(api.maybeU32(null), null)
    check(api.maybeU32(0), 0)
    check(api.maybeU64(null), null)
    check(api.maybeU64(0L), 0L)
    check(api.maybeUsize(null), null)
    check(api.maybeUsize(7L), 7L)
    check(api.maybeI32(null), null)
    check(api.maybeI32(-1), -1)
    check(api.maybeF64(null), null)
    check(api.maybeF64(0.0), 0.0)
    check(api.maybeFlag(null), null)
    check(api.maybeFlag(false), false)
    check(api.maybeFlag(true), true)

    check(api.echoSpan(0L), 0L)
    check(api.echoSpan(1500L), 1500L)
    check(api.maybeSpan(null), null)
    check(api.maybeSpan(0L), 0L)
    check(api.maybeSpan(9L), 9L)

    check(api.echoText("héllo"), "héllo")
    check(api.maybeText(null), null)
    check(api.maybeText(""), "")
    check(api.echoList("[\"a\",\"b\"]"), "[\"a\",\"b\"]")
    check(api.echoBytes(byteArrayOf(1, 0, -1)).toList(), listOf<Byte>(1, 0, -1))
    check(api.echoBytes(byteArrayOf()).toList(), emptyList<Byte>())
    check(api.maybeBytes(null), null)
    check(api.maybeBytes(byteArrayOf())?.toList(), emptyList<Byte>())
    check(api.maybeBytes(byteArrayOf(2))?.toList(), listOf<Byte>(2))

    check(api.echoPace(Pace.SLOW_LANE), Pace.SLOW_LANE)
    check(api.echoPace(Pace.FAST), Pace.FAST)
    check(api.maybePace(null), null)
    check(api.maybePace(Pace.FAST), Pace.FAST)
    check(api.toneRank(Tone.LOW), 1)
    check(api.toneRank(Tone.HIGH), 2)
    check(api.checkedPace(Pace.SLOW_LANE), Pace.SLOW_LANE)
    check(api.checkedBytes(byteArrayOf(3, 4)).toList(), listOf<Byte>(3, 4))

    check(api.nap(1), 1)
    check(api.describe(1), "napped 1")
    api.touch(1)
    throws { api.touch(0) }
    throws { api.refuse() }

    // Structs and data enums cross as their serde JSON.
    val shelf = Shelf(
        bigCount = -1L, small = -1, ratio = 0.5, enabled = true, title = "a \"b\"\nc é", note = null,
        tags = listOf("x", "y"), blob = byteArrayOf(0, -1), wait = 1500L, pace = Pace.SLOW_LANE,
        inner = Settings(7), weights = mapOf("k" to -3),
    )
    val echoed = api.echoShelf(shelf)
    check(echoed.copy(blob = shelf.blob), shelf)
    check(echoed.blob.toList(), shelf.blob.toList())
    check(api.shelfSizes(shelf.copy(tags = emptyList())), "0 2 1.5s")
    check(api.echoShelf(shelf.copy(tags = emptyList(), note = "n", inner = null)).note, "n")
    check(api.maybeShelf(null), null)
    check(api.maybeShelf(shelf)?.bigCount, -1L)
    check(api.readLevel(Settings(9)), 9)
    listOf(Outer.Empty, Outer.Count(-1), Outer.Pair(2, "p"), Outer.Holding(Settings(3)), Outer.Named("f", null))
        .forEach { check(api.echoOuter(it), it) }
    listOf(Inline.Nothing, Inline.Wrapped(Settings(4)), Inline.Spelled("w")).forEach { check(api.echoInline(it), it) }
    listOf(Beside.Off, Beside.Level(-1), Beside.Both(Long.MIN_VALUE, false)).forEach { check(api.echoBeside(it), it) }

    listOf(Boxed.Settings(Settings(1)), Boxed.String("s"), Boxed.Long(-1L), Boxed.List(listOf(Settings(2))), Boxed.Boxed)
        .forEach { check(api.echoBoxed(it), it) }
    check(api.echoInline(Inline.Bag(mapOf("a" to 1, "kind" to 2))), Inline.Bag(mapOf("a" to 1)))
    val empty = Sparse(count = null, name = "", items = emptyList(), extra = emptyMap())
    check(api.echoSparse(empty), empty)
    val full = Sparse(count = 0, name = "n", items = listOf(3), extra = mapOf("k" to 4))
    check(api.echoSparse(full), full)

    // Methods, on a struct value and on a handle.
    check(Settings.preset(3), Settings(3))
    check(Settings(4).doubled(), 8)
    check(Settings(1).plus(Settings(2)), Settings(3))
    Counter.new(5).use { counter ->
        check(counter.count(), 5)
        counter.add(2).use { check(it.count(), 7) }
        check(counter.nonzero(), 5)
        check(api.countOf(counter), 5)
        check(counter.checkedTake(1), 4)
        throws { counter.checkedTake(9) }
        check(counter.labelled(shelf, Pace.FAST), "a \"b\"\nc é 5 Fast")
    }
    Counter.new(0).use { check(it.nonzero(), null) }

    println("kotlin/native: $checks checks passed")
}
