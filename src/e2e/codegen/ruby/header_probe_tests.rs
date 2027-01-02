//! The generated RSpec header assertions, run with a real interpreter and the few RSpec names they use.

use super::RubyTestClientRenderer;
use crate::e2e::codegen::client::{header_probe, http_call};
use crate::test_support::toolchain;

const RSPEC: &str = r#"
def describe(_name) = yield
def it(_name) = yield
def mock_server_url = ENV.fetch('SUT_URL')
def eq(want) = ->(got) { got == want }
def be_nil = ->(got) { got.nil? }
Expectation = Struct.new(:got) do
  def to(matcher) = matcher.call(got) || raise("unexpected #{got.inspect}")
  def not_to(matcher) = matcher.call(got) && raise("unexpected #{got.inspect}")
end
def expect(got) = Expectation.new(got)
"#;

#[test]
fn header_expectations_hold_against_a_real_server() {
    let Some(ruby) = toolchain::RUBY.open() else {
        return;
    };
    header_probe::assert_cases(|_, (_, _, header, expected, _), url| {
        let mut test = String::new();
        http_call::render_http_test(
            &mut test,
            &RubyTestClientRenderer,
            &header_probe::fixture("probe", header, expected),
        );
        header_probe::outcome(
            std::process::Command::new(&ruby)
                .args(["-e", &format!("{RSPEC}\n{test}")])
                .env("SUT_URL", url),
        )
    });
}
