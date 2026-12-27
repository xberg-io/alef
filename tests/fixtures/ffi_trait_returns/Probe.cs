using System;
using System.Runtime.InteropServices;
using Sample;

#nullable enable

public sealed class Scorer : IScorer
{
    public string Name => "host";

    public string Version => "1";

    public void Initialize()
    {
    }

    public void Shutdown()
    {
    }

    public uint? MaybeCount(bool present) => present ? 5u : null;

    public long? MaybeOffset(bool present) => present ? -7L : null;

    public string? MaybeLabel(bool present) => present ? "tag" : null;

    public ulong? MaybeDelay(bool present) => present ? 20UL : null;

    public ulong Delay => 1500;

    public ulong CheckedDelay => 1600;

    public byte Small => 7;

    public double Ratio => 2.5;

    public uint CheckedCount => 3_000_000_000;

    public bool CheckedFlag => true;
}

public static class Probe
{
    public static void Main()
    {
        NativeLibrary.SetDllImportResolver(
            typeof(ScorerBridge).Assembly,
            (name, _, _) => name == "sample_ffi"
                ? NativeLibrary.Load(Environment.GetEnvironmentVariable("SAMPLE_FFI_LIBRARY")!)
                : IntPtr.Zero);
        ScorerBridge.Register(new Scorer());
        Console.WriteLine(SampleCoreConverter.RunScorer());
    }
}
