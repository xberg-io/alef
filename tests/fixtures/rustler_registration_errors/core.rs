#[derive(Debug)]
pub enum OcrError {
    Failed(String),
}

impl std::fmt::Display for OcrError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self::Failed(message) = self;
        formatter.write_str(message)
    }
}

impl std::error::Error for OcrError {}

impl From<String> for OcrError {
    fn from(message: String) -> Self {
        Self::Failed(message)
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Document {
    pub content: String,
    pub page_count: u32,
}

pub trait Plugin: Send + Sync {
    fn name(&self) -> &str;
    fn version(&self) -> String;
    fn initialize(&self) -> Result<(), OcrError>;
    fn shutdown(&self) -> Result<(), OcrError>;
}

pub trait OcrBackend: Plugin {
    fn supports_language(&self, language: String) -> bool;
    fn process_image(&self, image: String) -> Result<Document, OcrError>;
}

#[cfg_attr(alef, alef(skip))]
#[derive(Default)]
pub struct Registry(Vec<std::sync::Arc<dyn OcrBackend>>);

#[cfg_attr(alef, alef(skip))]
impl Registry {
    pub fn register(&mut self, backend: std::sync::Arc<dyn OcrBackend>) -> Result<(), OcrError> {
        if backend.name() == "taken" {
            return Err(OcrError::from("plugin name is already taken".to_string()));
        }
        self.0.push(backend);
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), OcrError> {
        self.0.retain(|backend| backend.name() != name);
        Ok(())
    }
}

#[cfg_attr(alef, alef(skip))]
pub struct Lock(std::sync::Mutex<Registry>);

#[cfg_attr(alef, alef(skip))]
impl Lock {
    pub fn write(&self) -> std::sync::MutexGuard<'_, Registry> {
        self.0.lock().expect("registry lock")
    }
}

#[cfg_attr(alef, alef(skip))]
pub fn registry() -> &'static Lock {
    static REGISTRY: std::sync::OnceLock<Lock> = std::sync::OnceLock::new();
    REGISTRY.get_or_init(|| Lock(std::sync::Mutex::new(Registry::default())))
}

/// The error type a bridge's stubs name.
pub type Error = OcrError;

pub mod plugins {
    pub fn unregister_backend(name: &str) -> Result<(), crate::OcrError> {
        Err(crate::OcrError::from(format!("no plugin named {name}")))
    }

    pub fn clear_backends() -> Result<(), crate::OcrError> {
        crate::registry().write().0.clear();
        Ok(())
    }
}
