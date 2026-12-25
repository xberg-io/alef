import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import sample.Callback;
import sample.NativeCancellationToken;
import sample.NodeContext;
import sample.OperationCancelledException;
import sample.SampleCoreRs;
import sample.VisitResult;
import sample.WorkConfig;

public final class Probe {
    private static final int LONG = 60_000;
    private static int checks;
    private static int inspected;

    public static void main(String[] args) throws Exception {
        Callback hook = new Callback() {
            @Override
            public VisitResult inspect(final NodeContext context) {
                inspected++;
                return new VisitResult.Skip();
            }
        };
        var plain = config(1, null);
        var hooked = config(1, hook);
        try (var token = new NativeCancellationToken()) {
            check(SampleCoreRs.process("a", null).text(), "a None");
            check(SampleCoreRs.process("a", null, token).text(), "a None");
            check(SampleCoreRs.process("b", plain, token).text(), "b None");
            check(SampleCoreRs.process("c", hooked).text(), "c Some(Skip)");
            check(SampleCoreRs.process("d", hooked, token).text(), "d Some(Skip)");
        }
        abandons(config(LONG, null));
        abandons(config(LONG, hook));
        check(inspected, 2);
        System.out.println("bridge cancellation: " + checks + " checks passed");
    }

    private static WorkConfig config(int millis, Callback hook) {
        return WorkConfig.builder().withMillis(millis).withHook(hook).build();
    }

    private static void abandons(WorkConfig config) throws Exception {
        int started = SampleCoreRs.started();
        int abandoned = SampleCoreRs.abandoned();
        try (var token = new NativeCancellationToken()) {
            var result = new CompletableFuture<Object>();
            var thread = new Thread(() -> {
                try {
                    result.complete(SampleCoreRs.process("slow", config, token));
                } catch (Throwable failure) {
                    result.complete(failure);
                }
            });
            thread.setDaemon(true);
            thread.start();
            long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(20);
            while (SampleCoreRs.started() == started) {
                if (result.isDone() || System.nanoTime() > deadline) {
                    throw new AssertionError("the Rust future never started: " + result.getNow(null));
                }
                Thread.sleep(5);
            }
            token.cancel();
            check(result.get(20, TimeUnit.SECONDS).getClass(), OperationCancelledException.class);
            check(SampleCoreRs.abandoned(), abandoned + 1);
        }
    }

    private static void check(Object actual, Object expected) {
        if (!java.util.Objects.equals(actual, expected)) {
            throw new AssertionError("check " + (checks + 1) + ": expected " + expected + ", got " + actual);
        }
        checks++;
    }
}
