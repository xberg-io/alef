import java.util.List;
import java.util.Map;
import java.util.Optional;
import sample.Entry;
import sample.Shelf;

public final class Probe {
    private static int checks;

    public static void main(String[] args) throws Exception {
        var names = List.of("0", "1");
        var labels = Map.of("size", 2);
        try (var shelf = Shelf.create()) {
            check(shelf.names(), names);
            check(shelf.entries(), List.of(new Entry("0"), new Entry("1")));
            check(shelf.labels(), labels);
            check(shelf.grouped(), Map.of(2, names));
            check(shelf.maybeNames(true), Optional.of(names));
            check(shelf.maybeNames(false), Optional.empty());
            check(shelf.maybeLabels(true), Optional.of(labels));
            check(shelf.maybeLabels(false), Optional.empty());
            check(shelf.checkedNames(false), names);
            try {
                shelf.checkedNames(true);
                throw new AssertionError("a failing call must throw");
            } catch (Exception expected) {
                check(expected.getMessage().contains("nap failed"), true);
            }
        }
        check(Shelf.defaults(), List.of("default"));
        System.out.println("opaque collection returns: " + checks + " checks passed");
    }

    private static void check(Object actual, Object expected) {
        checks++;
        if (!expected.equals(actual)) {
            throw new AssertionError("check " + checks + ": expected " + expected + ", got " + actual);
        }
    }
}
