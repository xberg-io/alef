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
            public String describe(Boolean flag, Integer count, Long offset, Double ratio, Long wait, Long maybeWait) {
                return flag + " " + count + " " + offset + " " + ratio + " " + wait + " " + maybeWait;
            }
        });
        System.out.println(SampleCoreRs.runScorer());
    }
}
