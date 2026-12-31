//! A fixture's `follow_up` calls (#1264) in C.

use crate::e2e::escape::sanitize_ident;
use crate::e2e::fixture::Fixture;
use std::fmt::Write as FmtWrite;

/// Add `fixture`'s follow-up calls to the test function already rendered for it in `out`.
///
/// Each step renders as a test function of its own, so its locals and early returns stay its own,
/// then becomes a `static` helper the fixture's test calls last. A step that does not pass ends
/// the test there. ~keep
pub(super) fn append(
    out: &mut String,
    fixture: &Fixture,
    render_call: &impl Fn(&mut String, &Fixture) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    if fixture.follow_up.is_empty() {
        return Ok(());
    }
    let fn_name = sanitize_ident(&fixture.id);
    let declaration = format!("void test_{fn_name}(void) {{");
    let mut helpers = String::new();
    let mut calls = String::new();
    for (index, step) in fixture.follow_up_fixtures().enumerate() {
        let helper = format!("follow_up_{}_{fn_name}", index + 1);
        let mut rendered = String::new();
        render_call(&mut rendered, &step)?;
        let stub = super::test_backend::stub_id(&fixture.id, index + 1);
        rendered = rendered.replace(
            &super::test_backend::vtable_name(&fixture.id),
            &super::test_backend::vtable_name(&stub),
        );
        let renamed = format!("static void {helper}(void) {{");
        anyhow::ensure!(
            rendered.contains(&declaration),
            "C e2e generator: fixture `{}` has a follow-up call that renders no test function",
            fixture.id
        );
        helpers.push_str(&rendered.replacen(&declaration, &renamed, 1));
        helpers.push('\n');
        let _ = writeln!(calls, "    {helper}();");
        let _ = writeln!(
            calls,
            "    if (alef_current_test_status != ALEF_TEST_PASSED) {{ return; }}"
        );
    }
    let start = out.find(&declaration).ok_or_else(|| {
        anyhow::anyhow!(
            "C e2e generator: fixture `{}` has follow-up calls but rendered no test function",
            fixture.id
        )
    })?;
    let end = out[start..]
        .find("\n}\n")
        .map(|at| start + at + 1)
        .ok_or_else(|| anyhow::anyhow!("C e2e generator: unterminated test function `test_{fn_name}`"))?;
    out.insert_str(end, &calls);
    out.insert_str(start, &helpers);
    Ok(())
}
