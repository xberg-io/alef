import sample.NativeCancellationToken;
import sample.Role;
import sample.SampleCoreRs;
import sample.Scale;

public final class Probe {
    private static int checks;

    public static void main(String[] args) throws Exception {
        check(
                SampleCoreRs.widths(1, 2, 3, 4, 5, 6, 7, 8, true, (byte) 9, (byte) -10, (short) 11,
                        (short) -12, 13, Role.PASSAGE, 14),
                "12345678 true 9 -10 11 -12 13 Passage 14");
        var later = "12345678 true 9 11 Passage 14";
        check(SampleCoreRs.widthsLater(1, 2, 3, 4, 5, 6, 7, 8, true, (byte) 9, (short) 11, Role.PASSAGE, 14), later);
        try (var token = new NativeCancellationToken()) {
            check(
                    SampleCoreRs.widthsLater(1, 2, 3, 4, 5, 6, 7, 8, true, (byte) 9, (short) 11, Role.PASSAGE, 14,
                            token),
                    later);
        }
        check(SampleCoreRs.absentWidths(null, null, null, null, null), "None None None None None");
        check(
                SampleCoreRs.absentWidths(false, (byte) 1, (short) 2, Role.QUERY, 3),
                "Some(false) Some(1) Some(2) Some(Query) Some(3)");
        try (var scale = Scale.create()) {
            check(scale.weigh(true, (byte) 9, (short) 11, Role.PASSAGE), "true 9 11 Passage");
        }
        try (var scale = Scale.tuned(true, (byte) 9, Role.PASSAGE)) {
            check(scale.label(), "true 9 Passage");
        }
        try (var scale = Scale.tunedLater(false, (byte) 7)) {
            check(scale.label(), "false 7");
        }
        try (var token = new NativeCancellationToken(); var scale = Scale.tunedLater(true, (byte) 7, token)) {
            check(scale.label(), "true 7");
        }
        check(SampleCoreRs.collide(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28), 406);
        check(SampleCoreRs.collideLater(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28), "406");
        try (var token = new NativeCancellationToken()) {
            check(SampleCoreRs.collideLater(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, token), "406");
        }
        check(SampleCoreRs.collideText("a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "A", "B"), "abcdefghijklmnopqrstuvwxyzAB");
        try (var scale = Scale.collideWith(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28)) {
            check(scale.label(), "406");
            check(scale.collideMethod("a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s", "t", "u", "v", "w", "x", "y", "z", "A", "B"), "abcdefghijklmnopqrstuvwxyzAB");
        }
        System.out.println("parameter widths: " + checks + " checks passed");
    }

    private static void check(Object actual, Object expected) {
        checks++;
        if (!expected.equals(actual)) {
            throw new AssertionError("check " + checks + ": expected " + expected + ", got " + actual);
        }
    }
}
