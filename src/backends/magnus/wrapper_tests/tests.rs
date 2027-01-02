use crate::backends::magnus::MagnusBackend;
use crate::core::backend::Backend;
use crate::test_support::{dynamic_wrappers, toolchain};

/// Stands in for the `sorbet-runtime` gem and for loading the compiled extension.
const HOST_STUBS: &str = r#"
module T
  module Sig; def sig(*) = nil; end
  module Helpers; def interface! = nil; end
  class Configuration
    class << self; attr_accessor :call_validation_error_handler; end
  end
end
module Kernel
  alias alef_require require
  def require(name)
    name.to_s == "sorbet-runtime" || name.to_s.end_with?(".#{RbConfig::CONFIG["DLEXT"]}") || alef_require(name)
  end
end
"#;

#[test]
fn generated_ruby_specs_run_and_catch_broken_wrappers() {
    let config = dynamic_wrappers::config("ruby", "");
    let files = MagnusBackend
        .generate_public_api(&dynamic_wrappers::surface(), &config)
        .expect("generate");
    let Some(ruby) = toolchain::RSPEC.open() else {
        return;
    };
    let directory = tempfile::tempdir().expect("temporary project");
    dynamic_wrappers::write(directory.path(), &files);
    let project = directory.path().join("packages/ruby");
    std::fs::write(project.join("host_stubs.rb"), HOST_STUBS).expect("write stubs");
    let extension = if cfg!(target_os = "macos") { "bundle" } else { "so" };
    std::fs::write(project.join(format!("lib/demo_rb.{extension}")), "").expect("write extension placeholder");
    let native = project.join("lib/demo/native.rb");
    dynamic_wrappers::assert_suite_catches(
        &ruby,
        &[
            "-I",
            "lib",
            "-r",
            "rbconfig",
            "-r",
            "./host_stubs.rb",
            "-e",
            "require 'rspec/core'; exit RSpec::Core::Runner.run(['spec'])",
        ],
        &project,
        &[
            (
                &native,
                "{ 'type' => 'circle', 'radius' => fields.fetch(:radius) }",
                "{ 'type' => 'circle' }",
            ),
            (
                &native,
                "when \"circle\" then ShapeCircle",
                "when \"circle\" then ShapeDot",
            ),
            (&native, "def dot? = false", "def dot? = true"),
            (
                &native,
                "hash.key?(:radius) ? hash[:radius] : hash[\"radius\"]",
                "hash[:radius]",
            ),
        ],
    );
}
