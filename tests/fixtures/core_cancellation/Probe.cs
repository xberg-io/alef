using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;
using System.Threading.Tasks;
using Sample;

NativeLibrary.SetDllImportResolver(
    typeof(SampleCoreConverter).Assembly,
    (name, _, _) => name == "sample_ffi"
        ? NativeLibrary.Load(Environment.GetEnvironmentVariable("SAMPLE_FFI_LIBRARY")!)
        : IntPtr.Zero);

static void Require(bool condition, string what)
{
    if (!condition) throw new Exception(what);
}

static async Task Until(Func<bool> condition, string what)
{
    for (var attempt = 0; attempt < 500; attempt++)
    {
        if (condition()) return;
        await Task.Delay(10);
    }
    throw new Exception(what);
}

static async Task Cancels(string name, Func<CancellationToken, Task> start)
{
    var started = SampleCoreConverter.ScansStarted();
    var stopped = SampleCoreConverter.ScansStopped();
    using var source = new CancellationTokenSource();
    var running = start(source.Token);
    await Until(() => SampleCoreConverter.ScansStarted() == started + 1, $"{name}: native work never started");
    source.Cancel();
    try
    {
        await running;
        throw new Exception($"{name}: not cancelled");
    }
    catch (OperationCanceledException error)
    {
        Require(error.CancellationToken == source.Token, $"{name}: wrong token");
    }
    await Until(() => SampleCoreConverter.ScansStopped() == stopped + 1, $"{name}: native work never saw the token");
}

using (var source = new CancellationTokenSource())
{
    Require(await SampleCoreConverter.ScanAsync("quick") == 5, "quick scan");
    Require(await SampleCoreConverter.ScanAsync("quick", source.Token) == 5, "quick scan with a token");
}
Require(!SampleCoreConverter.FinishedScanCancelled(), "a finished call cancelled its token");
await Cancels("scan", token => SampleCoreConverter.ScanAsync("long", token));
await Cancels("scanBatch", token => SampleCoreConverter.ScanBatchAsync(new List<string> { "a", "b" }, token));
Console.WriteLine("core cancellation: passed");
