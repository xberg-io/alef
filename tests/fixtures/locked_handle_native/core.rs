pub struct Counter {
    hits: u32,
}

impl Counter {
    pub fn new() -> Counter {
        Counter { hits: 0 }
    }
    /// Stays pending, with the handle locked, until the host calls `release`.
    pub async fn add(&mut self) -> u32 {
        hold().await;
        self.hits += 1;
        self.hits
    }
    pub fn current(&self) -> u32 {
        self.hits
    }
    pub fn plus(&self, other: &Counter) -> u32 {
        self.hits * 100 + other.hits
    }
    pub fn absorb(&mut self, other: &Counter) {
        self.hits += other.hits;
    }
}

pub fn peek(counter: &Counter) -> u32 {
    counter.hits
}

pub fn open() -> Counter {
    Counter::new()
}

/// Whether an `add` call holds its handle's lock right now.
pub fn held() -> bool {
    HELD.load(std::sync::atomic::Ordering::SeqCst)
}

/// Lets every pending and later `add` call finish.
pub fn release() {
    RELEASED.store(true, std::sync::atomic::Ordering::SeqCst);
}

static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static RELEASED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(not(target_arch = "wasm32"))]
async fn hold() {
    use std::sync::atomic::Ordering;
    HELD.store(true, Ordering::SeqCst);
    for _ in 0..30_000 {
        if RELEASED.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[cfg(target_arch = "wasm32")]
async fn hold() {
    pause().await;
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(
    dead_code,
    reason = "only the merge probe pauses on native hosts; other host builds omit it"
)]
async fn pause() {
    std::thread::sleep(std::time::Duration::from_millis(1000));
}

/// wasm has no timer: hand the thread back to the event loop many times instead.
#[cfg(target_arch = "wasm32")]
async fn pause() {
    let mut turns = 1000;
    std::future::poll_fn(move |context| {
        if turns == 0 {
            return std::task::Poll::Ready(());
        }
        turns -= 1;
        context.waker().wake_by_ref();
        std::task::Poll::Pending
    })
    .await;
}
