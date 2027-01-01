package com.test;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

public final class NativePlatformMain {
    private static final String GLIBC_MAPS = "7f00-7f01 r--p 0 08:01 1 /usr/lib/x86_64-linux-gnu/libc.so.6\n"
            + "7f02-7f03 r-xp 0 08:01 2 /usr/lib64/ld-linux-x86-64.so.2\n"
            + "7f04-7f05 r--p 0 08:01 3 /opt/musl-tools/libfoo.so\n";
    private static final String MUSL_X86_64_MAPS = "7f00-7f01 r--p 0 08:01 1 /lib/ld-musl-x86_64.so.1\n";
    private static final String MUSL_AARCH64_MAPS = "7f00-7f01 r--p 0 08:01 1 /lib/ld-musl-aarch64.so.1\n";
    private static final String MUSL_LIBC_MAPS = "7f00-7f01 r--p 0 08:01 1 /lib/libc.musl-x86_64.so.1\n";

    private NativePlatformMain() {}

    public static void main(String[] args) throws Exception {
        classifierChoice();
        libcDetection();
        resourceFallback();
        loaderUsesTheChoice();
    }

    private static void classifierChoice() {
        expect("linux-x86_64", NativeLib.NativePlatform.resolveNativesRid("linux", "amd64", false));
        expect("linux-x86_64", NativeLib.NativePlatform.resolveNativesRid("linux", "x86_64", false));
        expect("linux-aarch64", NativeLib.NativePlatform.resolveNativesRid("linux", "aarch64", false));
        expect("linux-musl-x86_64", NativeLib.NativePlatform.resolveNativesRid("linux", "amd64", true));
        expect("linux-musl-aarch64", NativeLib.NativePlatform.resolveNativesRid("linux", "aarch64", true));
        expect("macos-arm64", NativeLib.NativePlatform.resolveNativesRid("mac os x", "aarch64", true));
        expect("windows-x86_64", NativeLib.NativePlatform.resolveNativesRid("windows 11", "amd64", true));
        expect("", NativeLib.NativePlatform.unsupportedHint("macos-arm64"));
        if (!NativeLib.NativePlatform.unsupportedHint("macos-x86_64").contains("Intel macOS (x86_64) is not supported")) {
            throw new AssertionError("an Intel Mac must be told why no library loads");
        }
    }

    private static void libcDetection() throws Exception {
        Path dir = Files.createTempDirectory("native-platform");
        expect(false, NativeLib.NativePlatform.isMuslProcess(write(dir, "glibc", GLIBC_MAPS)));
        expect(true, NativeLib.NativePlatform.isMuslProcess(write(dir, "musl-x86_64", MUSL_X86_64_MAPS)));
        expect(true, NativeLib.NativePlatform.isMuslProcess(write(dir, "musl-aarch64", MUSL_AARCH64_MAPS)));
        expect(true, NativeLib.NativePlatform.isMuslProcess(write(dir, "musl-libc", MUSL_LIBC_MAPS)));
        Path latin1 = dir.resolve("latin1");
        Files.write(latin1, ("7f00 /tmp/éÿ\n" + MUSL_X86_64_MAPS).getBytes(StandardCharsets.ISO_8859_1));
        expect(true, NativeLib.NativePlatform.isMuslProcess(latin1));
        expect(false, NativeLib.NativePlatform.isMuslProcess(dir.resolve("absent")));
        expect(false, NativeLib.NativePlatform.isMuslProcess(dir));
    }

    private static void resourceFallback() {
        List<String> asked = new ArrayList<>();
        expect("linux-musl-x86_64", NativeLib.NativePlatform.chooseNativesRid("linux", "amd64", true, rid -> true));
        expect("linux-x86_64", NativeLib.NativePlatform.chooseNativesRid("linux", "amd64", true, rid -> false));
        expect("linux-musl-aarch64", NativeLib.NativePlatform.chooseNativesRid("linux", "aarch64", true, rid -> true));
        expect("linux-aarch64", NativeLib.NativePlatform.chooseNativesRid("linux", "aarch64", true, rid -> false));
        expect("linux-x86_64", NativeLib.NativePlatform.chooseNativesRid("linux", "amd64", false, rid -> {
            asked.add(rid);
            return true;
        }));
        expect("linux-aarch64", NativeLib.NativePlatform.chooseNativesRid("linux", "aarch64", false, rid -> {
            asked.add(rid);
            return true;
        }));
        expect(0, asked.size());
        expect("macos-arm64", NativeLib.NativePlatform.chooseNativesRid("mac os x", "aarch64", true, rid -> true));
    }

    // The generated loader runs on this JVM, which bundles no library, so even a musl JVM falls back to the glibc
    // classifier. Its error names the classifier it chose.
    private static void loaderUsesTheChoice() throws Exception {
        String osName = System.getProperty("os.name", "").toLowerCase(java.util.Locale.ROOT);
        String osArch = System.getProperty("os.arch", "").toLowerCase(java.util.Locale.ROOT);
        Path maps = Path.of("/proc/self/maps");
        if (!osName.contains("linux") || !Files.isReadable(maps)) {
            return;
        }
        String expected = NativeLib.NativePlatform.resolveNativesRid(osName, osArch, false);
        String message = "";
        try {
            Class.forName("com.test.NativeLib");
        } catch (Throwable failure) {
            for (Throwable cause = failure; cause != null; cause = cause.getCause()) {
                message += cause.getMessage() + " | ";
            }
        }
        if (!message.contains("(RID: " + expected + ")")) {
            throw new AssertionError("loader did not name " + expected + ": " + message);
        }
    }

    private static Path write(Path dir, String name, String contents) throws Exception {
        return Files.writeString(dir.resolve(name), contents);
    }

    private static void expect(Object expected, Object actual) {
        if (!expected.equals(actual)) {
            throw new AssertionError("expected " + expected + " but got " + actual);
        }
    }
}
