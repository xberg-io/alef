using System;
using System.Globalization;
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

    public string Describe(bool? flag, uint? count, long? offset, double? ratio, ulong wait, ulong? maybeWait)
    {
        return string.Join(" ", Text(flag), Text(count), Text(offset), Text(ratio), Text(wait), Text(maybeWait));
    }

    private static string Text(object? value) =>
        value == null ? "null" : Convert.ToString(value, CultureInfo.InvariantCulture)!.ToLowerInvariant();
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
