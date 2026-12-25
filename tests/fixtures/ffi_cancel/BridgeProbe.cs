using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using Sample;

NativeLibrary.SetDllImportResolver(
    typeof(WorkConfig).Assembly,
    (name, _, _) => name == "sample_ffi"
        ? NativeLibrary.Load(Environment.GetEnvironmentVariable("SAMPLE_FFI_LIBRARY")!)
        : IntPtr.Zero);

const uint Long = 60_000;
var checks = 0;
var hook = new Hook();
var plain = new WorkConfig { Millis = 1 };
var hooked = new WorkConfig { Millis = 1, Hook = hook };

using (var source = new CancellationTokenSource())
{
    Check((await SampleCoreConverter.ProcessAsync("a", null)).Text, "a None");
    Check((await SampleCoreConverter.ProcessAsync("a", null, source.Token)).Text, "a None");
    Check((await SampleCoreConverter.ProcessAsync("b", plain, source.Token)).Text, "b None");
    Check((await SampleCoreConverter.ProcessAsync("c", hooked)).Text, "c Some(Skip)");
    Check((await SampleCoreConverter.ProcessAsync("d", hooked, source.Token)).Text, "d Some(Skip)");
}
await Abandons(new WorkConfig { Millis = Long });
await Abandons(new WorkConfig { Millis = Long, Hook = hook });
Check(hook.Inspected, 2);
Console.WriteLine($"bridge cancellation: {checks} checks passed");

void Check<T>(T actual, T expected)
{
    if (!Equals(actual, expected))
    {
        throw new InvalidOperationException($"check {checks + 1}: expected {expected}, got {actual}");
    }
    checks++;
}

async Task Abandons(WorkConfig config)
{
    var started = SampleCoreConverter.Started();
    var abandoned = SampleCoreConverter.Abandoned();
    using var source = new CancellationTokenSource();
    var running = SampleCoreConverter.ProcessAsync("slow", config, source.Token);
    var clock = Stopwatch.StartNew();
    while (SampleCoreConverter.Started() == started)
    {
        if (running.IsCompleted || clock.Elapsed > TimeSpan.FromSeconds(20))
        {
            await running;
            throw new InvalidOperationException("the Rust future never started");
        }
        await Task.Delay(5);
    }
    source.Cancel();
    try
    {
        await running.WaitAsync(TimeSpan.FromSeconds(20));
        throw new InvalidOperationException("the call was not cancelled");
    }
    catch (OperationCanceledException cancelled)
    {
        Check(cancelled.CancellationToken == source.Token, true);
    }
    Check(SampleCoreConverter.Abandoned(), abandoned + 1);
}

sealed class Hook : ICallback
{
    public int Inspected { get; private set; }

    public VisitResult Inspect(NodeContext context)
    {
        Inspected++;
        return new VisitResult.Skip();
    }
}
