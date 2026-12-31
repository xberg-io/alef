import java.util.List;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import java.util.function.BooleanSupplier;
import sample.NativeCancellationToken;
import sample.OperationCancelledException;
import sample.SampleCoreRs;

public final class Probe {
    @FunctionalInterface
    private interface Call {
        Object run(NativeCancellationToken token) throws Exception;
    }

    public static void main(String[] args) throws Exception {
        require(SampleCoreRs.scan("quick") == 5, "quick scan");
        try (var token = new NativeCancellationToken()) {
            require(SampleCoreRs.scan("quick", token) == 5, "quick scan with a token");
        }
        require(!SampleCoreRs.finishedScanCancelled(), "a finished call cancelled its token");
        cancels("scan", token -> SampleCoreRs.scan("long", token));
        cancels("scanBatch", token -> SampleCoreRs.scanBatch(List.of("a", "b"), token));
        System.out.println("core cancellation: passed");
    }

    private static void cancels(String name, Call call) throws Exception {
        var started = SampleCoreRs.scansStarted();
        var stopped = SampleCoreRs.scansStopped();
        try (var token = new NativeCancellationToken()) {
            var running = CompletableFuture.supplyAsync(() -> {
                try {
                    call.run(token);
                    return false;
                } catch (OperationCancelledException expected) {
                    return true;
                } catch (Exception other) {
                    throw new IllegalStateException(other);
                }
            });
            until(() -> query(SampleCoreRs::scansStarted) == started + 1, name + ": native work never started");
            token.cancel();
            require(running.get(20, TimeUnit.SECONDS), name + ": not cancelled");
        }
        until(() -> query(SampleCoreRs::scansStopped) == stopped + 1, name + ": native work never saw the token");
    }

    @FunctionalInterface
    private interface Query {
        long get() throws Exception;
    }

    private static long query(Query query) {
        try {
            return query.get();
        } catch (Exception error) {
            throw new IllegalStateException(error);
        }
    }

    private static void until(BooleanSupplier condition, String what) throws InterruptedException {
        for (int attempt = 0; attempt < 500; attempt++) {
            if (condition.getAsBoolean()) {
                return;
            }
            Thread.sleep(10);
        }
        throw new AssertionError(what);
    }

    private static void require(boolean condition, String what) {
        if (!condition) {
            throw new AssertionError(what);
        }
    }
}
