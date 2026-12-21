pub struct Counter {
    hits: u32,
}

impl Counter {
    pub fn new() -> Counter {
        Counter { hits: 0 }
    }
    /// Stays pending, with the handle locked, long enough for the host to call again.
    pub async fn add(&mut self) -> u32 {
        pause().await;
        self.hits += 1;
        self.hits
    }
    pub fn current(&self) -> u32 {
        self.hits
    }
}

pub fn open() -> Counter {
    Counter::new()
}

#[cfg(not(target_arch = "wasm32"))]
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
