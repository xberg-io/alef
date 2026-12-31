#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Job {
    pub count: u32,
}

impl Job {
    pub async fn total(&self) -> u32 {
        self.count
    }

    pub async fn add(&self, extra: u32, label: Option<String>) -> String {
        format!("{}:{}", self.count + extra, label.unwrap_or_default())
    }

    pub async fn greet(&self, name: &str) -> String {
        format!("{name} {}", self.count)
    }

    pub async fn next(&self) -> Job {
        Job { count: self.count + 1 }
    }

    pub async fn touch(&self) {}

    pub async fn check(&self, fail: bool) -> Result<u32, JobError> {
        if fail { Err(JobError::Failed) } else { Ok(self.count) }
    }

    pub async fn bump(&mut self, by: u32) {
        self.count += by;
    }

    pub async fn try_bump(&mut self, by: u32) -> Result<(), JobError> {
        if by == 0 {
            return Err(JobError::Failed);
        }
        self.count += by;
        Ok(())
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
