using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using Sample;

NativeLibrary.SetDllImportResolver(
    typeof(Napper).Assembly,
    (name, _, _) => name == "sample_ffi"
        ? NativeLibrary.Load(Environment.GetEnvironmentVariable("SAMPLE_FFI_LIBRARY")!)
        : IntPtr.Zero);

const uint Long = 60_000;
var checks = 0;

using (var napper = Napper.New())
{
    Func<uint, CancellationToken, Task<object>> nap =
        async (millis, token) => await SampleCoreConverter.NapAsync(millis, token);
    Func<uint, CancellationToken, Task<object>> describe =
        async (millis, token) => await SampleCoreConverter.DescribeAsync(millis, token);
    Func<uint, CancellationToken, Task<object>> rest =
        async (millis, token) => await Napper.RestAsync(millis, token);
    Func<uint, CancellationToken, Task<object>> napOnce =
        async (millis, token) => await napper.NapOnceAsync(millis, token);
    Func<uint, CancellationToken, Task<object>> napCounted =
        async (millis, token) => await napper.NapCountedAsync(millis, token);
    var calls = new[] { nap, describe, rest, napOnce, napCounted };

    using (var source = new CancellationTokenSource())
    {
        Check(await SampleCoreConverter.NapAsync(1), 1u);
        Check(await nap(1, source.Token), 1u);
        Check(await SampleCoreConverter.DescribeAsync(1), "napped 1");
        Check(await describe(1, source.Token), "napped 1");
        Check(await Napper.RestAsync(1), 1u);
        Check(await rest(1, source.Token), 1u);
        Check(await napper.NapOnceAsync(1), 1u);
        Check(await napOnce(1, CancellationToken.None), 1u);
    }
    Check(SampleCoreConverter.Finished(), 8u);
    Check(SampleCoreConverter.Abandoned(), 0u);

    // Start a call that would run for a minute, cancel it and require the Rust future to be dropped.
    foreach (var call in calls)
    {
        var started = SampleCoreConverter.Started();
        var finished = SampleCoreConverter.Finished();
        var abandoned = SampleCoreConverter.Abandoned();
        using var source = new CancellationTokenSource();
        var running = call(Long, source.Token);
        await AwaitStarted(started + 1);
        source.Cancel();
        await Cancelled(running, source.Token);
        // Already dropped, not merely scheduled to be, when the task has thrown.
        Check(SampleCoreConverter.Abandoned(), abandoned + 1);
        Check(SampleCoreConverter.Finished(), finished);
    }
    // The abandoned `&mut self` call changed nothing and left its handle usable.
    Check(napper.Naps(), 0u);
    using (var source = new CancellationTokenSource())
    {
        Check(await napCounted(1, source.Token), 1u);
    }
    Check(await napper.NapCountedAsync(1), 2u);

    // A token cancelled beforehand never starts the future.
    {
        var started = SampleCoreConverter.Started();
        var dropped = SampleCoreConverter.Finished() + SampleCoreConverter.Abandoned();
        var token = new CancellationToken(canceled: true);
        foreach (var call in calls)
        {
            await Cancelled(call(Long, token), token);
        }
        Check(SampleCoreConverter.Started(), started);
        Check(SampleCoreConverter.Finished() + SampleCoreConverter.Abandoned(), dropped);
        Check(napper.Naps(), 2u);
    }

    // A call queued behind a running one on the same handle is cancelled on its own.
    using (var first = new CancellationTokenSource())
    using (var second = new CancellationTokenSource())
    {
        var started = SampleCoreConverter.Started();
        var abandoned = SampleCoreConverter.Abandoned();
        var running = napOnce(Long, first.Token);
        await AwaitStarted(started + 1);
        var queued = napOnce(Long, second.Token);
        await Task.Delay(100);
        second.Cancel();
        await Cancelled(queued, second.Token);
        Check(running.IsCompleted, false);
        Check(SampleCoreConverter.Started(), started + 1);
        Check(SampleCoreConverter.Abandoned(), abandoned);
        first.Cancel();
        await Cancelled(running, first.Token);
        Check(SampleCoreConverter.Abandoned(), abandoned + 1);
    }

    // One token cancels every call it was passed to.
    using (var shared = new CancellationTokenSource())
    {
        var started = SampleCoreConverter.Started();
        var abandoned = SampleCoreConverter.Abandoned();
        var one = nap(Long, shared.Token);
        var two = rest(Long, shared.Token);
        await AwaitStarted(started + 2);
        shared.Cancel();
        await Cancelled(one, shared.Token);
        await Cancelled(two, shared.Token);
        Check(SampleCoreConverter.Abandoned(), abandoned + 2);
    }
}

// An absent `Duration` must reach Rust as absent, not as zero.
{
    using var shapes = Shapes.New();
    Check(await SampleCoreConverter.FreeSpanAsync(null), null);
    Check(await SampleCoreConverter.FreeSpanAsync(0), 0ul);
    Check(await Shapes.StaticSpanAsync(null), null);
    Check(await Shapes.StaticSpanAsync(0), 0ul);
    Check(await shapes.SpanAsync(null), null);
    Check(await shapes.SpanAsync(0), 0ul);
    using var absent = Shapes.Placed("abc", Mode.Slow, null);
    Check(absent.Base(), 319u);
    using var present = Shapes.Placed("abc", Mode.Fast, 0);
    Check(present.Base(), 320u);
    using var unflagged = Shapes.Flagged(null);
    using var off = Shapes.Flagged(false);
    using var on = Shapes.Flagged(true);
    Check(unflagged.Base(), 9u);
    Check(off.Base(), 0u);
    Check(on.Base(), 1u);
}

// A data-carrying enum is passed and returned as a value, and a fieldless one comes back as itself.
{
    using var shapes = Shapes.New();
    using var source = new CancellationTokenSource();
    var token = source.Token;
    var sized = new Choice.Sized(5);
    var empty = new Choice.Empty();
    Check(await SampleCoreConverter.FreeChoiceAsync(sized), 105u);
    Check(await SampleCoreConverter.FreeChoiceAsync(empty, token), 1u);
    Check(await SampleCoreConverter.FreeOptionalChoiceAsync(null), 0u);
    Check(await SampleCoreConverter.FreeOptionalChoiceAsync(sized, token), 105u);
    Check<Choice>(await SampleCoreConverter.FreeEchoChoiceAsync(sized), sized);
    Check<Choice>(await SampleCoreConverter.FreeEchoChoiceAsync(empty, token), empty);
    Check<Choice>(await Shapes.StaticChoiceAsync(sized), sized);
    Check(await shapes.ChooseAsync(sized), 105u);
    Check(await shapes.OptionalChooseAsync(null), 0u);
    Check(await shapes.OptionalChooseAsync(empty, token), 1u);
    Check<Choice>(await shapes.ChoiceAsync(7), new Choice.Sized(7));

    Check(await SampleCoreConverter.FreeCurrentAsync(Mode.Fast), Mode.Fast);
    Check(await SampleCoreConverter.FreeCurrentAsync(Mode.Slow, token), Mode.Slow);
    Check(await SampleCoreConverter.FreeMaybeAsync(null), null);
    Check(await SampleCoreConverter.FreeMaybeAsync(Mode.Slow), Mode.Slow);
    Check(await Shapes.StaticCurrentAsync(Mode.Fast), Mode.Fast);
    Check(await Shapes.StaticMaybeAsync(null, token), null);
    Check(await Shapes.StaticMaybeAsync(Mode.Fast), Mode.Fast);
    Check(await shapes.CurrentAsync(Mode.Fast, token), Mode.Fast);
    Check(await shapes.MaybeAsync(null), null);
    Check(await shapes.MaybeAsync(Mode.Slow), Mode.Slow);
    Check(shapes.Kind(), Mode.Fast);
}

// Factories, constructors, capsule pointers and byte results take a token too.
{
    Func<CancellationToken, Task<object>>[] slow =
    {
        async token => await Timed.AfterAsync(Long, token),
        token => Task.Run<object>(() => new Timed(Long, token)),
        token => Task.Run<object>(() => SampleCoreConverter.LoadGrammar(Long, token)),
        async token => await SampleCoreConverter.SnoozeAsync(Long, token),
    };
    foreach (var call in slow)
    {
        var started = SampleCoreConverter.Started();
        var abandoned = SampleCoreConverter.Abandoned();
        using var source = new CancellationTokenSource();
        var running = call(source.Token);
        await AwaitStarted(started + 1);
        source.Cancel();
        await Cancelled(running, source.Token);
        Check(SampleCoreConverter.Abandoned(), abandoned + 1);
    }
    using var live = new CancellationTokenSource();
    using var after = await Timed.AfterAsync(1);
    using var built = new Timed(2, live.Token);
    Check(after.Millis(), 1u);
    Check(built.Millis(), 2u);
    Check(Marshal.ReadInt32(SampleCoreConverter.LoadGrammar(1)), 14);
    Check(Marshal.ReadInt32(SampleCoreConverter.LoadGrammar(1, live.Token)), 14);
    Check(string.Join(",", await SampleCoreConverter.SnoozeAsync(1)), "1,1");
    Check(string.Join(",", await SampleCoreConverter.SnoozeAsync(2, live.Token)), "2,2");
}

Console.WriteLine($"cancellation: {checks} checks passed");

void Check<T>(T actual, T expected)
{
    if (!Equals(actual, expected))
    {
        throw new InvalidOperationException($"check {checks + 1}: expected {expected}, got {actual}");
    }
    checks++;
}

async Task Cancelled(Task<object> running, CancellationToken token)
{
    try
    {
        await running.WaitAsync(TimeSpan.FromSeconds(20));
    }
    catch (OperationCanceledException cancelled)
    {
        Check(cancelled.CancellationToken == token, true);
        return;
    }
    throw new InvalidOperationException($"check {checks + 1}: the call was not cancelled");
}

async Task AwaitStarted(uint expected)
{
    var clock = Stopwatch.StartNew();
    while (SampleCoreConverter.Started() < expected)
    {
        if (clock.Elapsed > TimeSpan.FromSeconds(20))
        {
            throw new InvalidOperationException("the Rust future never started");
        }
        await Task.Delay(5);
    }
}
