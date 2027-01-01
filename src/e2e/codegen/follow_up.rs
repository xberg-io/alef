//! Shared support for a fixture's `follow_up` calls.
//!
//! A backend renders each step as a test of its own, renames that into a private helper, and
//! calls the helpers from the main test before the main test's teardown. A step must not tear
//! down what it registered when its helper returns, because a later step may call through it, so
//! its teardown is deferred to the end of the main test.

use std::cell::{Cell, RefCell};

use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

use super::{InclusionDecision, MULTI_CALL_LANGUAGES, fixture_inclusion};

thread_local! {
    static IN_STEP: Cell<bool> = const { Cell::new(false) };
    static DEFERRED_TEARDOWN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Each fixture followed by its follow-up calls, for analysis that must cover every call:
/// imports, helpers and harness setup.
pub(crate) fn every_call<'a>(fixtures: impl IntoIterator<Item = &'a Fixture>) -> Vec<Fixture> {
    fixtures
        .into_iter()
        .flat_map(|fixture| std::iter::once(fixture.clone()).chain(fixture.sequence_fixtures()))
        .collect()
}

/// Render every step of `fixture`; `render` receives the step's 1-based position. Call this
/// before rendering the main test, which collects the teardown the steps deferred.
pub(crate) fn render_steps(fixture: &Fixture, render: impl FnMut(&Fixture, usize) -> String) -> Vec<String> {
    render_each(fixture.follow_up_fixtures(), render)
}

/// [`render_steps`] for the generators that render `setup` and `cleanup` as steps too: the
/// positions run over `setup`, then `follow_up`, then `cleanup`.
pub(crate) fn render_sequence(fixture: &Fixture, render: impl FnMut(&Fixture, usize) -> String) -> Vec<String> {
    render_each(fixture.sequence_fixtures(), render)
}

fn render_each(steps: impl Iterator<Item = Fixture>, mut render: impl FnMut(&Fixture, usize) -> String) -> Vec<String> {
    DEFERRED_TEARDOWN.with(|deferred| deferred.borrow_mut().clear());
    steps
        .enumerate()
        .map(|(index, step)| {
            IN_STEP.set(true);
            let rendered = render(&step, index + 1);
            IN_STEP.set(false);
            rendered
        })
        .collect()
}

/// Whether the call being rendered is a follow-up step, whose test method becomes a helper.
pub(crate) fn in_step() -> bool {
    IN_STEP.get()
}

/// Move a step's teardown out of its helper, to run at the end of the main test.
pub(crate) fn defer_step_teardown(teardown: &mut Vec<String>) {
    if in_step() {
        DEFERRED_TEARDOWN.with(|deferred| deferred.borrow_mut().append(teardown));
    }
}

/// The teardown the steps deferred, each statement once.
pub(crate) fn take_deferred_teardown() -> Vec<String> {
    let mut lines = DEFERRED_TEARDOWN.with(|deferred| std::mem::take(&mut *deferred.borrow_mut()));
    let mut seen = std::collections::HashSet::new();
    lines.retain(|line| seen.insert(line.clone()));
    lines
}

/// Finish a test's teardown statements. A step's are deferred; the main test runs its
/// follow-up calls first, then its own teardown, then what the steps deferred.
pub(crate) fn settle_teardown(teardown: &mut Vec<String>, fixture: &Fixture, call: impl Fn(usize) -> String) {
    if in_step() {
        defer_step_teardown(teardown);
        return;
    }
    if fixture.follow_up.is_empty() {
        return;
    }
    let own = std::mem::take(teardown);
    teardown.extend((1..=fixture.follow_up.len()).map(call));
    teardown.extend(own);
    for line in take_deferred_teardown() {
        if !teardown.contains(&line) {
            teardown.push(line);
        }
    }
}

/// Why `fixture`'s `follow_up` calls keep it out of `language`'s suite.
pub(crate) fn exclusion(fixture: &Fixture, language: &str, e2e_config: &E2eConfig) -> Option<&'static str> {
    if fixture.follow_up.is_empty() {
        return None;
    }
    if !MULTI_CALL_LANGUAGES.contains(&language) {
        return Some("`follow_up` is not rendered for this language");
    }
    if fixture.is_http_test() || fixture.assertions.iter().any(|a| a.assertion_type == "error") {
        return Some("`follow_up` cannot follow an HTTP test or a call that asserts an `error`");
    }
    // A step the language cannot call would leave the chain half rendered.
    fixture.follow_up_fixtures().find_map(|step| {
        let call = e2e_config.resolve_call_for_fixture(
            step.call.as_deref(),
            &step.id,
            &step.resolved_category(),
            &step.tags,
            &step.input,
        );
        if call.effective_function(language).is_none() {
            return Some("`follow_up` step has no callable function");
        }
        match fixture_inclusion(&step, language, e2e_config) {
            InclusionDecision::Include => None,
            InclusionDecision::Exclude(reason) => Some(reason),
        }
    })
}

/// `fixture` and its follow-up calls: what per-file analysis (imports, setup files) has to read.
pub(crate) fn with_follow_up_steps(fixture: &Fixture) -> impl Iterator<Item = Fixture> + '_ {
    std::iter::once(fixture.clone()).chain(fixture.sequence_fixtures())
}

/// Whether the main call or any follow-up call asserts something.
pub(crate) fn declares_assertions(fixture: &Fixture) -> bool {
    !fixture.assertions.is_empty() || fixture.follow_up.iter().any(|step| !step.assertions.is_empty())
}
