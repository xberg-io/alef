//! The crate-private helper generated bindings use to keep a synchronous foreign callback off
//! an async runtime worker.
//!
//! Async trait methods already dispatch through `spawn_blocking`; a synchronous method, a
//! visitor callback or a synthetic plugin lifecycle hook instead runs on whichever thread the
//! core calls from, normally a Tokio worker. This module emits one shared decision point so
//! every backend routes that work the same way.

/// Name of the emitted helper in every generated Rust binding crate.
#[cfg(test)]
pub const RUN_OFF_WORKER: &str = "alef_run_off_worker";

/// Emit the crate-private `alef_run_off_worker` helper into a generated `lib.rs`.
pub fn helper_source() -> String {
    crate::codegen::template_env::render("generators/worker_offload.rs.jinja", crate::alef_context! {})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helper_moves_work_only_on_a_multi_thread_runtime() {
        let source = helper_source();
        assert!(
            source.contains("tokio::runtime::Handle::try_current()"),
            "the helper must detect whether a runtime is driving this thread:\n{source}"
        );
        assert!(
            source.contains("handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread"),
            "a current-thread runtime must take the direct-call branch:\n{source}"
        );
        assert!(
            source.contains("tokio::task::block_in_place(f)"),
            "a multi-thread runtime must move the work into block_in_place:\n{source}"
        );
        assert!(
            source.contains(&format!("fn {RUN_OFF_WORKER}<F, R>")),
            "the shared helper name is part of the generated contract:\n{source}"
        );
    }

    /// Compile the emitted helper against a stand-in `tokio` and drive each decision branch.
    ///
    /// The fixture stubs only the two items the helper names, so the test proves the emitted
    /// source's control flow without needing a real runtime or a Tokio dev-dependency: no
    /// runtime and a current-thread runtime call directly, multi-thread moves into
    /// `block_in_place`.
    #[test]
    fn emitted_helper_calls_directly_outside_a_multi_thread_runtime() {
        let dir = tempfile::tempdir().expect("tempdir must succeed");
        // `cargo test` also builds the library without `cfg(test)` for doctests, where only the
        // test module calls the helper; CI's `-D warnings` would reject that build as dead code. ~keep
        let lib_rs = format!(
            r#"#![cfg_attr(not(test), allow(dead_code))]

{helper}

mod tokio {{
    pub mod runtime {{
        use std::cell::Cell;

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum RuntimeFlavor {{
            CurrentThread,
            MultiThread,
        }}

        thread_local! {{
            static FLAVOR: Cell<Option<RuntimeFlavor>> = const {{ Cell::new(None) }};
        }}

        pub struct Handle;

        impl Handle {{
            pub fn try_current() -> Result<Handle, ()> {{
                FLAVOR.with(|flavor| flavor.get().map(|_| Handle)).ok_or(())
            }}

            pub fn runtime_flavor(&self) -> RuntimeFlavor {{
                FLAVOR.with(|flavor| flavor.get().expect("a handle implies a flavor"))
            }}
        }}

        pub fn set_current(flavor: Option<RuntimeFlavor>) {{
            FLAVOR.with(|cell| cell.set(flavor));
        }}
    }}

    pub mod task {{
        use std::cell::Cell;

        thread_local! {{
            static CALLED: Cell<bool> = const {{ Cell::new(false) }};
        }}

        pub fn block_in_place<F: FnOnce() -> R, R>(f: F) -> R {{
            CALLED.with(|called| called.set(true));
            f()
        }}

        pub fn block_in_place_was_called() -> bool {{
            CALLED.with(|called| called.get())
        }}

        pub fn reset() {{
            CALLED.with(|called| called.set(false));
        }}
    }}
}}

#[cfg(test)]
mod tests {{
    use super::*;

    fn run_once() -> i32 {{
        alef_run_off_worker(|| 42)
    }}

    #[test]
    fn no_runtime_calls_directly() {{
        tokio::runtime::set_current(None);
        tokio::task::reset();
        assert!(!alef_should_block_in_place());
        assert_eq!(run_once(), 42);
        assert!(!tokio::task::block_in_place_was_called());
    }}

    #[test]
    fn current_thread_runtime_calls_directly() {{
        tokio::runtime::set_current(Some(tokio::runtime::RuntimeFlavor::CurrentThread));
        tokio::task::reset();
        assert!(!alef_should_block_in_place());
        assert_eq!(run_once(), 42);
        assert!(!tokio::task::block_in_place_was_called());
    }}

    #[test]
    fn multi_thread_runtime_moves_into_block_in_place() {{
        tokio::runtime::set_current(Some(tokio::runtime::RuntimeFlavor::MultiThread));
        tokio::task::reset();
        assert!(alef_should_block_in_place());
        assert_eq!(run_once(), 42);
        assert!(tokio::task::block_in_place_was_called());
    }}
}}
"#,
            helper = helper_source()
        );
        std::fs::create_dir_all(dir.path().join("src")).expect("src dir");
        std::fs::write(
            dir.path().join("Cargo.toml"),
            r#"[package]
name = "alef_worker_offload_fixture"
version = "0.1.0"
edition = "2024"
"#,
        )
        .expect("Cargo.toml");
        std::fs::write(dir.path().join("src/lib.rs"), lib_rs).expect("src/lib.rs");

        let output = std::process::Command::new("cargo")
            .args(["test", "--offline", "--quiet"])
            .current_dir(dir.path())
            .env("CARGO_INCREMENTAL", "0")
            .output()
            .expect("cargo test must run");
        assert!(
            output.status.success(),
            "the emitted helper must keep the direct-call branches direct:\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
    }
}
