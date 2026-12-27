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
            public byte[] render() {
                return new byte[] {1, 0, -1};
            }

            @Override
            public byte[] checked_render(boolean fail) throws Exception {
                if (fail) {
                    throw new Exception("boom");
                }
                return new byte[] {2, 0};
            }

            @Override
            public byte[] maybe_render(boolean present) {
                return present ? new byte[] {3} : null;
            }

            @Override
            public byte[] checked_maybe_render(boolean present) {
                return present ? new byte[] {4, 0, 4} : null;
            }

            @Override
            public byte[] blank() {
                return new byte[0];
            }

            @Override
            public byte[] echo(byte[] buffer) {
                return buffer;
            }

            @Override
            public byte[] maybe_blank() {
                return new byte[0];
            }
        });
        System.out.println(SampleCoreRs.runScorer());
    }
}
