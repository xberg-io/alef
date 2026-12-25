import java.nio.file.Path;
import java.util.Optional;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import sample.Choice;
import sample.Forge;
import sample.Gauge;
import sample.Mode;
import sample.NativeCancellationToken;
import sample.Napper;
import sample.OperationCancelledException;
import sample.Parcel;
import sample.SampleCoreRs;
import sample.SampleCoreRsException;
import sample.Shapes;
import sample.Ticket;
import sample.Timed;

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
        shapes();
        System.out.println("cancellation: " + checks + " checks passed");
    }

    /** Every parameter and return shape through the static and the instance emitter. */
    private static void shapes() throws Exception {
        var path = Path.of("a", "b");
        try (var shapes = Shapes.create();
                var token = new NativeCancellationToken()) {
            check(Shapes.staticMode(Mode.SLOW), 1);
            check(Shapes.staticMode(Mode.FAST, token), 2);
            check(Shapes.staticOptionalMode(null), 0);
            check(Shapes.staticOptionalMode(Mode.FAST), 2);
            check(Shapes.staticOptionalMode(null, token), 0);
            check(Shapes.staticCount(null), Optional.empty());
            check(Shapes.staticCount(0L), Optional.of(0L));
            check(Shapes.staticCount(5L), Optional.of(5L));
            check(Shapes.staticSpan(null), Optional.empty());
            check(Shapes.staticSpan(0L), Optional.of(0L));
            check(Shapes.staticPath(path), path);
            check(Shapes.staticPath(path, token), path);
            check(Shapes.staticOptionalPath(null), Optional.empty());
            check(Shapes.staticOptionalPath(path), Optional.of(path));
            check(Shapes.staticOptionalPath(null, token), Optional.empty());
            check(Shapes.staticOptionalPath(path, token), Optional.of(path));

            check(shapes.mode(Mode.SLOW), 11);
            check(shapes.mode(Mode.FAST, token), 12);
            check(shapes.optionalMode(null), 10);
            check(shapes.optionalMode(Mode.FAST), 12);
            check(shapes.optionalMode(null, token), 10);
            check(shapes.count(null), Optional.empty());
            check(shapes.count(0L), Optional.of(0L));
            check(shapes.count(5L), Optional.of(5L));
            check(shapes.span(null), Optional.empty());
            check(shapes.span(0L), Optional.of(0L));
            check(shapes.path(path), path);
            check(shapes.path(path, token), path);
            check(shapes.optionalPath(null), Optional.empty());
            check(shapes.optionalPath(path), Optional.of(path));
            check(shapes.optionalPath(null, token), Optional.empty());
            check(shapes.optionalPath(path, token), Optional.of(path));

            check(SampleCoreRs.freeMode(Mode.SLOW), 1);
            check(SampleCoreRs.freeMode(Mode.FAST, token), 2);
            check(SampleCoreRs.freeOptionalMode(null), 0);
            check(SampleCoreRs.freeOptionalMode(Mode.FAST), 2);
            check(SampleCoreRs.freeOptionalMode(null, token), 0);
            check(SampleCoreRs.freeRank(Mode.FAST), 2);
            check(SampleCoreRs.freeSpan(null), Optional.empty());
            check(SampleCoreRs.freeSpan(0L), Optional.of(0L));

            check(SampleCoreRs.freeCurrent(Mode.FAST), Mode.FAST);
            check(SampleCoreRs.freeCurrent(Mode.SLOW, token), Mode.SLOW);
            check(SampleCoreRs.freeMaybe(null), Optional.empty());
            check(SampleCoreRs.freeMaybe(Mode.SLOW), Optional.of(Mode.SLOW));
            check(Shapes.staticCurrent(Mode.FAST), Mode.FAST);
            check(Shapes.staticCurrent(Mode.SLOW, token), Mode.SLOW);
            check(Shapes.staticMaybe(null), Optional.empty());
            check(Shapes.staticMaybe(Mode.FAST, token), Optional.of(Mode.FAST));
            check(shapes.current(Mode.FAST), Mode.FAST);
            check(shapes.current(Mode.SLOW, token), Mode.SLOW);
            check(shapes.maybe(null), Optional.empty());
            check(shapes.maybe(Mode.SLOW), Optional.of(Mode.SLOW));
            check(shapes.kind(), Mode.FAST);
        }
        // `base` is a number that spells out the arguments the factory received.
        try (var shapes = Shapes.seeded(null, null, null)) {
            check(shapes.base(), 90);
        }
        try (var shapes = Shapes.seeded(Mode.FAST, 0L, path)) {
            check(shapes.base(), 203);
        }
        try (var shapes = Shapes.placed(path, Mode.SLOW, null)) {
            check(shapes.base(), 319);
        }
        try (var shapes = Shapes.placed(path, Mode.FAST, 0L)) {
            check(shapes.base(), 320);
        }
        try (var absent = Shapes.flagged(null);
                var off = Shapes.flagged(false);
                var on = Shapes.flagged(true)) {
            check(absent.base(), 9);
            check(off.base(), 0);
            check(on.base(), 1);
        }
        try (var absent = Shapes.open(null);
                var present = Shapes.open(4L)) {
            check(absent.base(), 9);
            check(present.base(), 4);
        }
        dataEnums();
        wrappers();
        infallible();
        presence();
        owned();
        parcels();
        handles();
        abandons((millis, token) -> Forge.strike(millis, token));
    }

    /** Capsule wrappers marshal handle parameters, and a `Copy` data enum is a value. */
    private static void handles() throws Exception {
        check(SampleCoreRs.freeGauge(new Gauge.Level(5)), 105);
        check(SampleCoreRs.freeGauge(new Gauge.Blank()), 1);
        try (var ticket = Ticket.create();
                var token = new NativeCancellationToken()) {
            check(grammarAbi(SampleCoreRs.loadDialect(ticket, new Choice.Empty(), 0)), 14);
            check(grammarAbi(SampleCoreRs.loadDialect(ticket, new Choice.Sized(1), 0, token)), 14);
            abandons((millis, cancel) -> SampleCoreRs.loadDialect(ticket, new Choice.Empty(), millis, cancel));
        }
    }

    /** A byte payload crosses by handle, on a single value and on a batch. */
    private static void parcels() throws Exception {
        var parcel = new Parcel(0, new byte[] {1, 2, 3});
        abandons((millis, token) -> SampleCoreRs.ship(parcel, millis, token));
        abandons((millis, token) -> SampleCoreRs.shipAll(java.util.List.of(parcel, parcel), millis, token));
        try (var token = new NativeCancellationToken()) {
            check(SampleCoreRs.ship(parcel, 1, token).weight(), 3);
            check(SampleCoreRs.shipAll(java.util.List.of(parcel, parcel), 1, token).size(), 2);
            token.cancel();
            cancelled(start((millis, cancel) -> SampleCoreRs.ship(parcel, millis, cancel), LONG, token));
            cancelled(start((millis, cancel) -> SampleCoreRs.shipAll(java.util.List.of(parcel), millis, cancel), LONG, token));
        }
    }

    /** An infallible call has no error of its own, and still reports that it was cancelled. */
    private static void infallible() throws Exception {
        abandons((millis, token) -> SampleCoreRs.doze(millis, token));
        abandons((millis, token) -> {
            SampleCoreRs.hush(millis, token);
            return null;
        });
        abandons((millis, token) -> SampleCoreRs.mumble(millis, token));
        try (var ticket = Ticket.create()) {
            abandons(ticket::hold);
            abandons(Ticket::rest);
            try (var token = new NativeCancellationToken()) {
                check(SampleCoreRs.doze(1), 1);
                check(SampleCoreRs.doze(2, token), 2);
                SampleCoreRs.hush(1, token);
                check(SampleCoreRs.mumble(1, token), "mumbled 1");
                check(ticket.hold(1, token), 3);
                check(Ticket.rest(1, token), 1);
            }
        }
    }

    /** A cancelled optional return throws; it is not read as an absent value. */
    private static void presence() throws Exception {
        abandons((millis, token) -> SampleCoreRs.maybeNap(millis, token));
        abandons((millis, token) -> SampleCoreRs.maybeDoze(millis, token));
        try (var ticket = Ticket.create()) {
            abandons(ticket::peek);
            try (var token = new NativeCancellationToken()) {
                check(SampleCoreRs.maybeNap(0, token), Optional.of(0));
                check(SampleCoreRs.maybeDoze(null, token), Optional.empty());
                check(SampleCoreRs.maybeDoze(1, token), Optional.of(1));
                check(ticket.peek(1, token), Optional.of(3));
            }
            try (var token = new NativeCancellationToken()) {
                token.cancel();
                cancelled(start((millis, cancel) -> SampleCoreRs.maybeDoze(null, cancel), 0, token));
                cancelled(start(ticket::peek, LONG, token));
            }
        }
    }

    /** A consuming call takes its handle with it, cancelled or not. */
    private static void owned() throws Exception {
        try (var token = new NativeCancellationToken()) {
            var spent = Ticket.create();
            check(spent.redeem(1, token), 3);
            consumed(spent);
        }
        var cancelledTicket = Ticket.create();
        abandons(cancelledTicket::redeem);
        consumed(cancelledTicket);
        try (var token = new NativeCancellationToken()) {
            token.cancel();
            var unstarted = Ticket.create();
            cancelled(start(unstarted::redeem, LONG, token));
            consumed(unstarted);
        }
    }

    private static void consumed(Ticket ticket) throws Exception {
        try {
            ticket.hold(1);
            throw new AssertionError("a consumed ticket still answered");
        } catch (SampleCoreRsException expected) {
            check(expected.getCause().getMessage(), "Ticket is closed");
        }
        ticket.close();
    }

    /** A data-carrying enum is passed and returned as a value, like a record. */
    private static void dataEnums() throws Exception {
        var sized = new Choice.Sized(5);
        var empty = new Choice.Empty();
        try (var shapes = Shapes.create();
                var token = new NativeCancellationToken()) {
            check(SampleCoreRs.freeChoice(sized), 105);
            check(SampleCoreRs.freeChoice(empty, token), 1);
            check(SampleCoreRs.freeOptionalChoice(null), 0);
            check(SampleCoreRs.freeOptionalChoice(sized), 105);
            check(SampleCoreRs.freeOptionalChoice(null, token), 0);
            check(SampleCoreRs.freeEchoChoice(sized), sized);
            check(SampleCoreRs.freeEchoChoice(empty, token), empty);
            check(Shapes.staticChoice(sized), sized);
            check(Shapes.staticChoice(empty, token), empty);
            check(shapes.choose(sized), 105);
            check(shapes.choose(empty, token), 1);
            check(shapes.optionalChoose(null), 0);
            check(shapes.optionalChoose(empty), 1);
            check(shapes.optionalChoose(sized, token), 105);
            check(shapes.choice(7), new Choice.Sized(7));
        }
    }

    /** Factories, capsule pointers and byte results take a token too. */
    private static void wrappers() throws Exception {
        abandons((millis, token) -> Timed.after(millis, token));
        abandons((millis, token) -> Timed.create(millis, token));
        abandons((millis, token) -> SampleCoreRs.loadGrammar(millis, token));
        abandons((millis, token) -> SampleCoreRs.snooze(millis, token));
        try (var token = new NativeCancellationToken();
                var after = Timed.after(1);
                var built = Timed.create(2, token)) {
            check(after.millis(), 1);
            check(built.millis(), 2);
            check(grammarAbi(SampleCoreRs.loadGrammar(1)), 14);
            check(grammarAbi(SampleCoreRs.loadGrammar(1, token)), 14);
            check(java.util.Arrays.toString(SampleCoreRs.snooze(1)), "[1, 1]");
            check(java.util.Arrays.toString(SampleCoreRs.snooze(2, token)), "[2, 2]");
        }
    }

    private static int grammarAbi(java.lang.foreign.MemorySegment grammar) {
        return grammar.reinterpret(4).get(java.lang.foreign.ValueLayout.JAVA_INT, 0);
    }

    /** Start a call that would run for a minute, cancel it and require the Rust future to be dropped. */
    private static void abandons(Call call) throws Exception {
        int started = SampleCoreRs.started();
        int finished = SampleCoreRs.finished();
        int abandoned = SampleCoreRs.abandoned();
        try (var token = new NativeCancellationToken()) {
            var running = start(call, LONG, token);
            try {
                awaitStarted(started + 1);
            } catch (AssertionError never) {
                throw new AssertionError("the Rust future never started; the call: " + running);
            }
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
