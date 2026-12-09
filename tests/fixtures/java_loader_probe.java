package com.test;

import java.util.regex.Matcher;
import java.util.regex.Pattern;

// Starts the generated loader on a chosen OS and architecture and prints the classifier it picked. The bundle holds
// no real library, so the loader always fails in the end, and its error names the classifier directory it chose.
public final class LoaderProbe {
    private LoaderProbe() {}

    public static void main(String[] args) {
        System.setProperty("os.name", args[0]);
        System.setProperty("os.arch", args[1]);
        StringBuilder message = new StringBuilder();
        try {
            Class.forName("com.test.NativeLib");
        } catch (Throwable failure) {
            for (Throwable cause = failure; cause != null; cause = cause.getCause()) {
                message.append(cause.getMessage()).append(" | ");
            }
        }
        Matcher rid = Pattern.compile("\\(RID: ([^)]+)\\)").matcher(message);
        System.out.println(rid.find() ? "RID=" + rid.group(1) : "NO-RID " + message);
    }
}
