import java.util.List;
import java.util.Map;
import java.util.Optional;
import sample.NativeCancellationToken;
import sample.SampleCoreRs;

public final class Probe {
    private static int checks;

    public static void main(String[] args) throws Exception {
        var headers = Map.of("accept", "text/plain");
        check(SampleCoreRs.headers(), headers);
        check(SampleCoreRs.nested(3), Map.of(3, List.of(3, 4)));
        check(SampleCoreRs.maybeHeaders(true), Optional.of(headers));
        check(SampleCoreRs.maybeHeaders(false), Optional.empty());
        check(SampleCoreRs.checkedHeaders(false), headers);
        try {
            SampleCoreRs.checkedHeaders(true);
            throw new AssertionError("a failing call must throw");
        } catch (Exception expected) {
            check(expected.getMessage().contains("nap failed"), true);
        }
        check(SampleCoreRs.headersLater(), headers);
        try (var token = new NativeCancellationToken()) {
            check(SampleCoreRs.headersLater(token), headers);
        }
        System.out.println("map returns: " + checks + " checks passed");
    }

    private static void check(Object actual, Object expected) {
        checks++;
        if (!expected.equals(actual)) {
            throw new AssertionError("check " + checks + ": expected " + expected + ", got " + actual);
        }
    }
}
