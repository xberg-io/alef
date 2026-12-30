#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Job {
    pub count: u32,
}

impl Job {
    pub async fn run(&self) {}

    pub async fn check(&self, fail: bool) -> Result<(), JobError> {
        if fail { Err(JobError::Failed) } else { Ok(()) }
    }

    pub async fn warm() {}

    pub async fn probe() -> Result<(), JobError> {
        Ok(())
    }
}

pub struct Client {
    calls: u32,
}

impl Client {
    pub fn new() -> Self {
        Client { calls: 0 }
    }

    pub async fn run(&self) {}

    pub async fn check(&self) -> Result<(), JobError> {
        if self.calls > 0 { Err(JobError::Failed) } else { Ok(()) }
    }

    pub async fn warm() {}

    pub async fn probe() -> Result<(), JobError> {
        Ok(())
    }
}

impl Default for Client {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug)]
pub enum JobError {
    Failed,
}

impl std::fmt::Display for JobError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("job failed")
    }
}

impl std::error::Error for JobError {}

pub async fn run_all() {}

pub async fn check_all(job: Job) -> Result<(), JobError> {
    let _ = job;
    Ok(())
}

pub async fn run_named(names: &[&str]) {
    let _ = names;
}

pub async fn check_named(names: &[&str]) -> Result<(), JobError> {
    let _ = names;
    Ok(())
}

pub async fn check_borrowed(job: &Job) -> Result<(), JobError> {
    let _ = job;
    Ok(())
}
