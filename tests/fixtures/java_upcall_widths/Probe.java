import sample.IScorer;
import sample.SampleCoreRs;
import sample.ScorerBridge;

public final class Probe {
    public static void main(String[] args) throws Exception {
        ScorerBridge.registerScorer(new IScorer() {
            @Override
            public String describe(boolean flag, byte tiny, byte signed, short medium, short shortOne, int count,
                    int offset, long big, float ratio, double exact, boolean lastFlag, byte lastTiny,
                    short lastMedium) {
                return flag + " " + tiny + " " + signed + " " + medium + " " + shortOne + " " + count + " " + offset
                        + " " + big + " " + ratio + " " + exact + " " + lastFlag + " " + lastTiny + " " + lastMedium;
            }

            @Override
            public String collide(int a, int b, int c, int d, int f, int g, int h) {
                return "" + a + b + c + d + f + g + h;
            }

            @Override
            public int tally(boolean flag, byte tiny, short medium) {
                return flag ? tiny + medium : 0;
            }
        }, "host");
        var actual = SampleCoreRs.runScorer();
        var expected = "true 9 -10 11 -12 13 -14 15 1.5 2.5 true 16 17 20 1234567";
        if (!expected.equals(actual)) {
            throw new AssertionError("expected " + expected + ", got " + actual);
        }
        System.out.println("upcall widths: passed");
    }
}
