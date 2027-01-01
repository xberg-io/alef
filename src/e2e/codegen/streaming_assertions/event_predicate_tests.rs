//! `stream.has_*_event` predicates of the targets that name no item type (alef#1593).

use super::StreamingFieldResolver;

fn predicate(language: &str) -> Option<String> {
    StreamingFieldResolver::accessor("stream.has_page_event", language, "chunks")
}

#[test]
fn a_target_that_names_no_item_type_checks_the_event_variant() {
    assert_eq!(
        predicate("php").as_deref(),
        Some("count(array_filter($chunks, fn($e) => ($e->type ?? null) === 'page')) > 0")
    );
    assert_eq!(
        predicate("swift").as_deref(),
        Some("chunks.contains(where: { e -> Bool in if case .page = e { return true }; return false })")
    );
    assert_eq!(
        predicate("ruby").as_deref(),
        Some("chunks.any? { |e| e.respond_to?(:page?) ? e.page? : (e[:type] || e['type']).to_s == 'page' }")
    );
    assert_eq!(
        predicate("elixir").as_deref(),
        Some("Enum.any?(chunks, fn e -> Map.get(e, :type) == \"page\" end)")
    );
    assert_eq!(predicate("csharp"), None);
    assert_eq!(predicate("dart"), None);
}
