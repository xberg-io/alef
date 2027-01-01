//! The Ruby and PHP runtimes poll futures on the host's calling thread. Compile the emitted helpers
//! and drive them as a host would: from a small-stack thread, with a non-`Send` future, and from a
//! forked child of a process that already used the runtime.
#![cfg(unix)]

/// What both fixtures share: a deep future, and a check run in a forked child.
const COMMON: &str = r#"
#[inline(never)]
fn descend(depth: usize) -> usize {
    let frame = std::hint::black_box([1u8; 64 * 1024]);
    if depth == 0 {
        return usize::from(frame[0]);
    }
    descend(depth - 1) + usize::from(std::hint::black_box(frame)[1])
}

async fn deep_not_send() -> usize {
    let held = std::rc::Rc::new(1);
    tokio::task::yield_now().await;
    descend(32) + *held
}

fn forked_child_succeeds(check: fn() -> bool) -> bool {
    // SAFETY: the child only runs `check` and exits; `alarm` kills it if it hangs.
    unsafe {
        let child = libc::fork();
        assert!(child >= 0, "fork failed");
        if child == 0 {
            libc::alarm(10);
            libc::_exit(i32::from(!check()));
        }
        let mut status = 0;
        assert_eq!(libc::waitpid(child, &mut status, 0), child, "waitpid failed");
        libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0
    }
}
"#;

/// A fork can land while another thread is still building the runtime. Each attempt runs in a forked
/// process whose runtime is not built yet, starts the build on a thread and forks a child at once; a
/// lock held across the build stays held in the child, which then never finishes its first call.
const FORK_DURING_FIRST_BUILD: &str = r#"
fn fork_during_first_build(first_use: fn() -> bool, check: fn() -> bool) -> bool {
    static STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    for _ in 0..40 {
        // SAFETY: the attempt process is single-threaded when it forks, runs and exits.
        unsafe {
            let attempt = libc::fork();
            assert!(attempt >= 0, "fork failed");
            if attempt == 0 {
                libc::alarm(60);
                let building = std::thread::spawn(move || {
                    STARTED.store(true, std::sync::atomic::Ordering::SeqCst);
                    first_use()
                });
                while !STARTED.load(std::sync::atomic::Ordering::SeqCst) {
                    std::hint::spin_loop();
                }
                let child_ok = forked_child_succeeds(check);
                let built_ok = building.join().unwrap_or(false);
                libc::_exit(i32::from(!(child_ok && built_ok)));
            }
            let mut status = 0;
            assert_eq!(libc::waitpid(attempt, &mut status, 0), attempt, "waitpid failed");
            if !(libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 0) {
                return false;
            }
        }
    }
    true
}
"#;

const LIBC_DEPENDENCY: &str = "libc = \"0.2\"\n";
const STACKER_AND_LIBC_DEPENDENCIES: &str = "stacker = \"0.1\"\nlibc = \"0.2\"\n";

fn run_fixture(name: &str, main_rs: String, dependencies: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("src")).expect("src dir");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n\
             tokio = {{ version = \"1\", features = [\"rt-multi-thread\"] }}\n{dependencies}"
        ),
    )
    .expect("Cargo.toml");
    std::fs::write(dir.path().join("src/main.rs"), main_rs).expect("main.rs");
    let output = std::process::Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(dir.path())
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("cargo run");
    assert!(
        output.status.success(),
        "{name}: {}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn ruby_runtime_helper_runs_deep_futures_reports_panics_and_survives_fork() {
    let helper = include_str!("../src/backends/magnus/templates/magnus_runtime_helper.rs.jinja");
    let main_rs = format!(
        r#"mod magnus {{
    #[derive(Debug)]
    pub struct Error(pub String);
    pub struct Ruby;
    impl Error {{
        pub fn new(_class: (), message: String) -> Self {{
            Self(message)
        }}
    }}
    impl Ruby {{
        pub unsafe fn get_unchecked() -> Self {{
            Self
        }}
        pub fn exception_runtime_error(&self) {{}}
    }}
}}

fn alef_magnus_relieve_dispatcher() {{}}
fn alef_magnus_enter_async_runtime() {{}}
fn alef_magnus_run_without_gvl<F: FnOnce() -> T, T>(callback: F) -> T {{
    callback()
}}

{helper}
{COMMON}
{FORK_DURING_FIRST_BUILD}
fn runtime() -> &'static tokio::runtime::Runtime {{
    alef_magnus_runtime().expect("runtime builds")
}}

fn deep() -> Result<usize, magnus::Error> {{
    alef_magnus_block_on(|| runtime().block_on(deep_not_send()))
}}

fn spawned() -> bool {{
    alef_magnus_block_on(|| {{
        runtime().block_on(runtime().spawn(async {{ 7 }}))
    }})
    .is_ok_and(|joined| joined.is_ok_and(|value| value == 7))
}}

fn main() {{
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {{
            assert!(fork_during_first_build(spawned, spawned), "fork during the first build");
            assert_eq!(deep().expect("deep future"), 34);
            let error = alef_magnus_block_on(|| runtime().block_on(async {{ panic!("boom") }}))
                .map(|(): ()| ())
                .expect_err("a panic is an error");
            assert!(error.0.contains("boom"), "{{}}", error.0);
            assert!(spawned(), "parent");
            assert!(forked_child_succeeds(spawned), "forked child");
        }})
        .expect("spawn")
        .join()
        .expect("join");
}}
"#
    );
    run_fixture("alef_ruby_runtime_fixture", main_rs, STACKER_AND_LIBC_DEPENDENCIES);
}

#[test]
fn r_runtime_helper_serves_a_forked_child() {
    let helper = include_str!("../src/backends/extendr/templates/r_runtime_helper.jinja");
    let main_rs = format!(
        r#"#![allow(dead_code)] // COMMON holds checks the other fixtures use
{helper}
{COMMON}
fn answers() -> bool {{
    alef_r_block_on(|| async {{ alef_r_call(|| 7) }}) == 7
}}

fn main() {{
    assert!(answers(), "parent");
    assert!(forked_child_succeeds(answers), "forked child");
    assert!(answers(), "parent after fork");
}}
"#
    );
    run_fixture("alef_r_fork_fixture", main_rs, LIBC_DEPENDENCY);
}

/// A worker thread can hold the state lock when R forks; the child inherits it locked, with no
/// thread left to release it, and must still rebuild its runtime.
#[test]
fn r_runtime_helper_serves_a_child_forked_while_the_state_lock_is_held() {
    let helper = include_str!("../src/backends/extendr/templates/r_runtime_helper.jinja");
    let main_rs = format!(
        r#"#![allow(dead_code)] // COMMON holds checks the other fixtures use
{helper}
{COMMON}
fn answers() -> bool {{
    alef_r_block_on(|| async {{ alef_r_call(|| 7) }}) == 7
}}

fn main() {{
    assert!(answers(), "parent");
    ALEF_R_STATE_LOCK.store(std::process::id(), std::sync::atomic::Ordering::SeqCst);
    assert!(forked_child_succeeds(answers), "forked child");
    ALEF_R_STATE_LOCK.store(0, std::sync::atomic::Ordering::SeqCst);
    assert!(answers(), "parent after fork");
}}
"#
    );
    run_fixture("alef_r_fork_locked_fixture", main_rs, LIBC_DEPENDENCY);
}

/// A nested call finishes while the R thread is busy with a callback of the outer call: a callback
/// the outer future posts after that must reach the outer call instead of being dropped.
#[test]
fn r_runtime_helper_keeps_callbacks_posted_while_a_nested_call_finishes() {
    let helper = include_str!("../src/backends/extendr/templates/r_runtime_helper.jinja");
    let main_rs = format!(
        r#"{helper}
use std::sync::Arc;
use std::sync::atomic::{{AtomicBool, Ordering}};
use std::time::Duration;

fn until(flag: &AtomicBool) {{
    while !flag.load(Ordering::SeqCst) {{
        std::thread::yield_now();
    }}
}}

fn main() {{
    let nested_open = Arc::new(AtomicBool::new(false));
    let serving = Arc::new(AtomicBool::new(false));
    let total = alef_r_block_on(move || async move {{
        let outer = tokio::task::spawn_blocking({{
            let (opened, serving) = (nested_open.clone(), serving.clone());
            move || {{
                alef_r_call(|| {{
                    alef_r_block_on(move || async move {{
                        opened.store(true, Ordering::SeqCst);
                        until(&serving);
                        1
                    }})
                }})
            }}
        }});
        let first = tokio::task::spawn_blocking({{
            let serving = serving.clone();
            move || {{
                until(&nested_open);
                // The nested call runs this and finishes meanwhile.
                alef_r_call(move || {{
                    serving.store(true, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(200));
                    2
                }})
            }}
        }});
        let second = tokio::task::spawn_blocking(move || {{
            until(&serving);
            std::thread::sleep(Duration::from_millis(100));
            alef_r_call(|| 4)
        }});
        outer.await.expect("outer") + first.await.expect("first") + second.await.expect("second")
    }});
    assert_eq!(total, 7);
}}
"#
    );
    run_fixture("alef_r_nested_fixture", main_rs, "");
}

#[test]
fn php_runtime_runs_deep_non_send_futures_and_survives_fork() {
    let helper = include_str!("../src/backends/php/templates/php_runtime.rs.jinja");
    let main_rs = format!(
        r#"mod ext_php_rs {{
    pub mod exception {{
        #[derive(Debug)]
        pub struct PhpException;
        impl PhpException {{
            pub fn from_message(_message: String) -> Self {{
                Self
            }}
        }}
    }}
}}

type PhpResult<T> = Result<T, ext_php_rs::exception::PhpException>;

{helper}
{COMMON}
{FORK_DURING_FIRST_BUILD}
/// Calls into the runtime the way the generated bindings do, with `?` into a `PhpResult`.
fn run<F: std::future::Future>(future: F) -> PhpResult<F::Output> {{
    Ok(WORKER_RUNTIME.block_on(future)?)
}}

fn spawned() -> bool {{
    run(async {{ tokio::spawn(async {{ 7 }}).await }})
        .is_ok_and(|joined| joined.is_ok_and(|value| value == 7))
}}

fn main() {{
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {{
            assert!(fork_during_first_build(spawned, spawned), "fork during the first build");
            assert_eq!(run(deep_not_send()).expect("runtime builds"), 34);
            assert!(spawned(), "parent");
            assert!(forked_child_succeeds(spawned), "forked child");
        }})
        .expect("spawn")
        .join()
        .expect("join");
}}
"#
    );
    run_fixture("alef_php_runtime_fixture", main_rs, STACKER_AND_LIBC_DEPENDENCIES);
}
