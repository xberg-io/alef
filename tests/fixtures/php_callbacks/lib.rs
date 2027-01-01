//! The core crate of the PHP callback fixture: `api.rs` is what alef binds.
include!("api.rs");

pub mod registry {
    use super::{Backend, Error};
    use std::sync::{Arc, OnceLock};

    #[derive(Default)]
    pub struct Registry(Vec<Arc<dyn Backend>>);

    impl Registry {
        pub fn register(&mut self, backend: Arc<dyn Backend>) -> Result<(), Error> {
            backend.initialize()?;
            self.0.retain(|other| other.name() != backend.name());
            self.0.push(backend);
            Ok(())
        }

        pub fn get(&self, name: &str) -> Option<Arc<dyn Backend>> {
            self.0.iter().find(|backend| backend.name() == name).cloned()
        }

        pub fn names(&self) -> Vec<String> {
            self.0.iter().map(|backend| backend.name().to_owned()).collect()
        }

        pub(crate) fn take(&mut self, name: Option<&str>) -> Vec<Arc<dyn Backend>> {
            let (taken, kept) = std::mem::take(&mut self.0)
                .into_iter()
                .partition(|backend| name.is_none_or(|name| backend.name() == name));
            self.0 = kept;
            taken
        }
    }

    pub fn get_backend_registry() -> &'static parking_lot::RwLock<Registry> {
        static REGISTRY: OnceLock<parking_lot::RwLock<Registry>> = OnceLock::new();
        REGISTRY.get_or_init(Default::default)
    }
}

pub mod backend {
    use super::Error;

    pub fn unregister_backend(name: &str) -> Result<(), Error> {
        let removed = super::registry::get_backend_registry().write().take(Some(name));
        removed.iter().try_for_each(|backend| backend.shutdown())
    }

    pub fn clear_backends() -> Result<(), Error> {
        let removed = super::registry::get_backend_registry().write().take(None);
        removed.iter().try_for_each(|backend| backend.shutdown())
    }
}

pub mod service {
    use super::{Counter, Error};

    /// Bound as a service: both methods read a `Counter` handle, which takes its lock.
    pub struct Runner(u32);

    impl Runner {
        pub fn new() -> Runner {
            Runner(0)
        }

        pub fn limit(&mut self, counter: &Counter) {
            self.0 = counter.total();
        }

        pub fn run(&self, counter: Counter) -> Result<(), Error> {
            match counter.total().checked_sub(self.0) {
                Some(_) => Ok(()),
                None => Err(Error::Plugin {
                    message: "the counter is under its limit".into(),
                    source: None,
                }),
            }
        }
    }
}
