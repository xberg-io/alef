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

    public byte[] Render => new byte[] { 1, 0, 255 };

    public byte[] CheckedRender(bool fail) => fail ? throw new InvalidOperationException("boom") : new byte[] { 2, 0 };

    public byte[]? MaybeRender(bool present) => present ? new byte[] { 3 } : null;

    public byte[]? CheckedMaybeRender(bool present) => present ? new byte[] { 4, 0, 4 } : null;

    public byte[] Blank => Array.Empty<byte>();

    public byte[]? MaybeBlank => Array.Empty<byte>();

    public byte[] Echo(byte[] buffer) => buffer;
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
