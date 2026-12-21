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

const WATCHDOG: std::time::Duration = std::time::Duration::from_secs(20);
const SHORT_SLEEP: std::time::Duration = std::time::Duration::from_millis(50);
const LARGE_FUTURE_BYTES: usize = 160 * 1024;

fn runtime_with(workers: usize, blocking_threads: usize) -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .max_blocking_threads(blocking_threads)
        .enable_time()
        .build()
        .expect("test runtime")
}

/// Fails instead of hanging when `work` deadlocks.
fn within_watchdog<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (done, result) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(work()));
    result
        .recv_timeout(WATCHDOG)
        .expect("deadlock: the work never finished")
}

#[test]
fn should_keep_timers_running_while_every_worker_waits_on_a_nested_call() {
    let finished = within_watchdog(|| {
        const WORKERS: usize = 4;
        let runtime: &'static tokio::runtime::Runtime = Box::leak(Box::new(runtime_with(WORKERS, 64)));
        let all_busy = std::sync::Arc::new(std::sync::Barrier::new(WORKERS));
        let calls: Vec<_> = (0..WORKERS)
            .map(|_| {
                let all_busy = std::sync::Arc::clone(&all_busy);
                runtime.spawn(async move {
                    all_busy.wait();
                    alef_block_on(runtime, tokio::time::sleep(SHORT_SLEEP));
                })
            })
            .collect();
        calls
            .into_iter()
            .map(|call| runtime.block_on(call).expect("nested call"))
            .count()
    });

    assert_eq!(finished, 4);
}

#[test]
fn should_not_exhaust_the_blocking_pool_the_futures_depend_on() {
    let finished = within_watchdog(|| {
        const CALLS: usize = 2;
        let runtime = runtime_with(2, CALLS);
        let all_running = tokio::sync::Barrier::new(CALLS);
        std::thread::scope(|scope| {
            let calls: Vec<_> = (0..CALLS)
                .map(|_| {
                    scope.spawn(|| {
                        alef_block_on(&runtime, async {
                            all_running.wait().await;
                            tokio::task::spawn_blocking(|| 1_usize).await.expect("blocking work")
                        })
                    })
                })
                .collect();
            calls.into_iter().map(|call| call.join().expect("call")).sum::<usize>()
        })
    });

    assert_eq!(finished, 2);
}

fn call_back_into_the_library(runtime: &'static tokio::runtime::Runtime, depth: u32) -> u32 {
    if depth == 0 {
        return 0;
    }
    alef_block_on(runtime, async move {
        tokio::task::spawn_blocking(move || call_back_into_the_library(runtime, depth - 1) + 1)
            .await
            .expect("callback")
    })
}

#[test]
fn should_let_callbacks_reenter_with_one_blocking_thread_per_level() {
    const DEPTH: u32 = 8;

    let reached = within_watchdog(|| {
        let runtime = Box::leak(Box::new(runtime_with(2, DEPTH as usize)));
        call_back_into_the_library(runtime, DEPTH)
    });

    assert_eq!(reached, DEPTH);
}

struct SetOnDrop<'a>(&'a std::sync::atomic::AtomicBool);

impl Drop for SetOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[test]
fn should_release_the_future_before_unwinding_out_of_a_local_set() {
    let (panicked, released) = within_watchdog(|| {
        let runtime = runtime_with(2, 16);
        tokio::task::LocalSet::new().block_on(&runtime, async {
            let released = std::sync::atomic::AtomicBool::new(false);
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let guard = SetOnDrop(&released);
                alef_block_on(get_ffi_runtime(), async move {
                    let _guard = guard;
                    tokio::time::sleep(SHORT_SLEEP * 4).await;
                });
            }));
            (outcome.is_err(), released.load(std::sync::atomic::Ordering::SeqCst))
        })
    });

    assert!(
        released,
        "the call returned while its future could still use the caller's frame"
    );
    assert!(
        panicked,
        "a LocalSet forbids `block_in_place`; update the documented limit"
    );
}

#[test]
fn should_accept_a_large_future_from_a_small_host_stack() {
    let sum = on_small_thread(|| {
        alef_block_on(get_ffi_runtime(), async {
            let held = std::hint::black_box([1_u8; LARGE_FUTURE_BYTES]);
            tokio::task::yield_now().await;
            held.iter().map(|byte| usize::from(*byte)).sum::<usize>()
        })
    });

    assert_eq!(sum, LARGE_FUTURE_BYTES);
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
