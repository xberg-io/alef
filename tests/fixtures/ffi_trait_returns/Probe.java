import sample.IScorer;
import sample.SampleCoreRs;
import sample.ScorerBridge;

public final class Probe {
    public static void main(String[] args) throws Exception {
        ScorerBridge.registerScorer(new IScorer() {
            @Override
            public String name() {
                return "host";
            }

            @Override
            public String version() {
                return "1";
            }

            @Override
            public Integer maybe_count(boolean present) {
                return present ? 5 : null;
            }

            @Override
            public Long maybe_offset(boolean present) {
                return present ? -7L : null;
            }

            @Override
            public String maybe_label(boolean present) {
                return present ? "tag" : null;
            }

            @Override
            public Long maybe_delay(boolean present) {
                return present ? 20L : null;
            }

            @Override
            public Long delay() {
                return 1500L;
            }

            @Override
            public Long checked_delay() {
                return 1600L;
            }

            @Override
            public byte small() {
                return 7;
            }

            @Override
            public double ratio() {
                return 2.5;
            }

            @Override
            public int checked_count() {
                return (int) 3_000_000_000L;
            }

            @Override
            public boolean checked_flag() {
                return true;
            }
        });
        System.out.println(SampleCoreRs.runScorer());
    }
}
