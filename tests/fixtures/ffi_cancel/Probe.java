import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import sample.NativeCancellationToken;
import sample.Napper;
import sample.OperationCancelledException;
import sample.SampleCoreRs;

public final class Probe {
    private static final int LONG = 60_000;
    private static int checks;

    @FunctionalInterface
    private interface Call {
        Object run(int millis, NativeCancellationToken token) throws Exception;
    }

    public static void main(String[] args) throws Exception {
        try (var napper = Napper.create()) {
            Call nap = SampleCoreRs::nap;
            Call describe = SampleCoreRs::describe;
            Call rest = Napper::rest;
            Call napOnce = napper::napOnce;
            Call napCounted = napper::napCounted;

            try (var token = new NativeCancellationToken()) {
                check(SampleCoreRs.nap(1), 1);
                check(nap.run(1, token), 1);
                check(SampleCoreRs.describe(1), "napped 1");
                check(describe.run(1, token), "napped 1");
                check(Napper.rest(1), 1);
                check(rest.run(1, token), 1);
                check(napper.napOnce(1), 1);
                check(napOnce.run(1, token), 1);
                check(Napper.blink(), 7);
                check(Napper.blink(token), 7);
                check(java.util.Arrays.toString(Napper.stamp()), "[1, 2]");
                check(java.util.Arrays.toString(Napper.stamp(token)), "[1, 2]");
            }
            check(SampleCoreRs.finished(), 8);
            check(SampleCoreRs.abandoned(), 0);

            for (var call : new Call[] {nap, describe, rest, napOnce, napCounted}) {
                abandons(call);
            }
            // The abandoned `&mut self` call changed nothing and left its handle usable.
            check(napper.naps(), 0);
            try (var token = new NativeCancellationToken()) {
                check(napCounted.run(1, token), 1);
            }
            check(napper.napCounted(1), 2);

            // A token cancelled beforehand never starts the future.
            int started = SampleCoreRs.started();
            int dropped = SampleCoreRs.finished() + SampleCoreRs.abandoned();
            try (var token = new NativeCancellationToken()) {
                token.cancel();
                for (var call : new Call[] {nap, describe, rest, napOnce, napCounted}) {
                    cancelled(start(call, LONG, token));
                }
            }
            check(SampleCoreRs.started(), started);
            check(SampleCoreRs.finished() + SampleCoreRs.abandoned(), dropped);
            check(napper.naps(), 2);

            // A call queued behind a running one on the same handle is cancelled on its own.
            try (var first = new NativeCancellationToken();
                    var second = new NativeCancellationToken()) {
                int before = SampleCoreRs.started();
                int abandoned = SampleCoreRs.abandoned();
                var running = start(napOnce, LONG, first);
                awaitStarted(before + 1);
                var queued = start(napOnce, LONG, second);
                Thread.sleep(100);
                second.cancel();
                cancelled(queued);
                check(running.isDone(), false);
                check(SampleCoreRs.started(), before + 1);
                check(SampleCoreRs.abandoned(), abandoned);
                first.cancel();
                cancelled(running);
                check(SampleCoreRs.abandoned(), abandoned + 1);
            }

            // One token cancels every call it was passed to.
            try (var shared = new NativeCancellationToken()) {
                int before = SampleCoreRs.started();
                int abandoned = SampleCoreRs.abandoned();
                var one = start(nap, LONG, shared);
                var two = start(rest, LONG, shared);
                awaitStarted(before + 2);
                shared.cancel();
                cancelled(one);
                cancelled(two);
                check(SampleCoreRs.abandoned(), abandoned + 2);
            }
        }
        System.out.println("cancellation: " + checks + " checks passed");
    }

    /** Start a call that would run for a minute, cancel it and require the Rust future to be dropped. */
    private static void abandons(Call call) throws Exception {
        int started = SampleCoreRs.started();
        int finished = SampleCoreRs.finished();
        int abandoned = SampleCoreRs.abandoned();
        try (var token = new NativeCancellationToken()) {
            var running = start(call, LONG, token);
            awaitStarted(started + 1);
            token.cancel();
            cancelled(running);
            // Already dropped, not merely scheduled to be, when the call has thrown.
            check(SampleCoreRs.abandoned(), abandoned + 1);
        }
        check(SampleCoreRs.finished(), finished);
    }

    private static CompletableFuture<Object> start(Call call, int millis, NativeCancellationToken token) {
        var result = new CompletableFuture<Object>();
        var thread = new Thread(() -> {
            try {
                result.complete(call.run(millis, token));
            } catch (Throwable failure) {
                result.completeExceptionally(failure);
            }
        });
        thread.setDaemon(true);
        thread.start();
        return result;
    }

    private static void cancelled(CompletableFuture<Object> running) throws Exception {
        Object outcome = running.handle((value, failure) -> failure != null ? failure : value)
                .get(20, TimeUnit.SECONDS);
        check(outcome == null ? null : outcome.getClass(), OperationCancelledException.class);
    }

    private static void awaitStarted(int expected) throws Exception {
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(20);
        while (SampleCoreRs.started() < expected) {
            if (System.nanoTime() > deadline) {
                throw new AssertionError("the Rust future never started");
            }
            Thread.sleep(5);
        }
    }

    private static void check(Object actual, Object expected) {
        if (!java.util.Objects.equals(actual, expected)) {
            throw new AssertionError("check " + (checks + 1) + ": expected " + expected + ", got " + actual);
        }
        checks++;
    }
}
