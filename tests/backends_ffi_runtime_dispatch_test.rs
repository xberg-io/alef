//! Behaviour of the runtime helpers emitted into generated FFI and JNI crates. `block_on` polls on the calling
//! host thread, so a deep future overflows that thread's stack and a re-entrant call from a runtime
//! thread panics. The templates have no placeholders, so they are compiled here exactly as emitted.

use std::sync::Mutex;

include!("../src/backends/ffi/templates/ffi_tokio_runtime.jinja");
include!("../src/codegen/templates/generators/wide_stack_block_on.rs.jinja");

const SMALL_HOST_STACK_BYTES: usize = 512 * 1024;
const DEEP_FRAMES: u32 = 96;

fn burn_stack(depth: u32) -> u64 {
    let mut frame = [0u8; 64 * 1024];
    frame[depth as usize % frame.len()] = 1;
    std::hint::black_box(&mut frame);
    let below = if depth == 0 { 0 } else { burn_stack(depth - 1) };
    below + u64::from(std::hint::black_box(&frame)[depth as usize % frame.len()])
}

fn on_small_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(SMALL_HOST_STACK_BYTES)
        .spawn(work)
        .expect("spawn host thread")
        .join()
        .expect("host thread")
}

#[test]
fn should_run_a_deep_future_from_a_small_host_stack() {
    let sum = on_small_thread(|| alef_block_on(get_ffi_runtime(), async { burn_stack(DEEP_FRAMES) }));

    assert_eq!(sum, u64::from(DEEP_FRAMES) + 1);
}

#[test]
#[allow(
    clippy::await_holding_lock,
    reason = "the guard across the await is the case under test"
)]
fn should_drive_a_non_send_future_that_borrows_from_the_caller() {
    let state = Mutex::new(1_u64);
    let mut seen = 0_u64;

    alef_block_on(get_ffi_runtime(), async {
        let guard = state.lock().expect("lock");
        tokio::task::yield_now().await;
        seen = *guard;
    });

    assert_eq!(seen, 1);
}

#[test]
fn should_allow_a_nested_call_from_a_runtime_worker() {
    let sum = alef_block_on(get_ffi_runtime(), async {
        tokio::spawn(async { alef_block_on(get_ffi_runtime(), async { 2_u64 }) })
            .await
            .expect("task")
    });

    assert_eq!(sum, 2);
}

#[test]
fn should_resume_a_panic_on_the_calling_thread() {
    let outcome = std::panic::catch_unwind(|| alef_block_on(get_ffi_runtime(), async { panic!("inside future") }));

    let payload: Box<dyn std::any::Any + Send> = outcome.expect_err("the future panicked");
    assert_eq!(payload.downcast_ref::<&str>(), Some(&"inside future"));
}

#[cfg(unix)]
mod fork {
    use super::*;
    use std::time::{Duration, Instant};

    unsafe extern "C" {
        fn fork() -> i32;
        fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
        fn kill(pid: i32, signal: i32) -> i32;
        fn _exit(status: i32) -> !;
    }

    const WNOHANG: i32 = 1;
    const SIGKILL: i32 = 9;

    fn spawn_and_sleep() -> u64 {
        alef_block_on(get_ffi_runtime(), async {
            tokio::spawn(async {
                tokio::time::sleep(Duration::from_millis(1)).await;
                7
            })
            .await
            .expect("task")
        })
    }

    #[test]
    fn should_serve_a_child_forked_after_the_runtime_started() {
        assert_eq!(spawn_and_sleep(), 7);

        // SAFETY: the child only runs the helper under test and leaves through `_exit`.
        let child = unsafe { fork() };
        if child == 0 {
            let served = std::panic::catch_unwind(spawn_and_sleep).is_ok_and(|value| value == 7);
            // SAFETY: ends the child without running the test harness's exit handlers.
            unsafe { _exit(i32::from(!served)) };
        }
        assert!(child > 0, "fork failed");

        let deadline = Instant::now() + Duration::from_secs(30);
        let mut status = 0;
        // SAFETY: `status` outlives the call and `child` is this process's own child.
        while unsafe { waitpid(child, &mut status, WNOHANG) } == 0 {
            if Instant::now() > deadline {
                // SAFETY: `child` is this process's own, still unreaped child.
                unsafe { kill(child, SIGKILL) };
                panic!("the forked child hung");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(status, 0, "the forked child failed");
        assert_eq!(spawn_and_sleep(), 7, "the parent keeps working");
    }
}
