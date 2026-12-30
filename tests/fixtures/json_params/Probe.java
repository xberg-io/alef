import java.util.List;
import java.util.Map;
import sample.Catalog;
import sample.Route;
import sample.SampleCoreRs;

public final class Probe {
    private static int checks = 0;

    private static void check(final String actual, final String expected) {
        if (!expected.equals(actual)) {
            throw new AssertionError("check " + (checks + 1) + ": expected " + expected + ", got " + actual);
        }
        checks++;
    }

    public static void main(final String[] args) throws Exception {
        final String text = "{\"type\":\"string\"}";
        final Map<String, Object> value = Map.of("type", "string");
        check(SampleCoreRs.freeSchema(text), text);
        check(SampleCoreRs.freeSchema(value), text);
        check(SampleCoreRs.freeOptionalSchema(null), "none");
        check(SampleCoreRs.freeOptionalSchema(List.of(1, 2)), "[1,2]");
        try (Route route = Route.create()) {
            check(route.requestSchema(text), text);
            check(route.requestSchema(value), text);
            check(route.paramsSchema(null), "none");
            check(route.paramsSchema(text), text);
            check(route.paramsSchema(value), text);
        }
        try (Route route = Route.withSchema(value)) {
            check(route.stored(), text);
        }
        try (Route route = Route.withOptionalSchema(null)) {
            check(route.stored(), "none");
        }
        try (Route route = Route.withOptionalSchema(text)) {
            check(route.stored(), text);
        }
        try (Catalog catalog = Catalog.fromSchema(value)) {
            check(String.valueOf(catalog != null), "true");
        }
        System.out.println("json parameters: " + checks + " checks passed");
    }
}
