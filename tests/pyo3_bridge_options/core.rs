use std::sync::Arc;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Job {
    pub attempts: u32,
}

#[derive(Debug)]
pub struct CoreError(pub String);

impl CoreError {
    pub fn new(message: String) -> Self {
        Self(message)
    }
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for CoreError {}

pub trait Worker: Send + Sync {
    fn work(&self, job: Job) -> Result<String, CoreError>;
}

pub fn run_worker(worker: Arc<dyn Worker>) -> Result<String, CoreError> {
    worker.work(Job { attempts: 3 })
}
