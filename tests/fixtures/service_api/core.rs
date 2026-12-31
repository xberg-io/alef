use std::collections::BTreeMap;
use std::error::Error;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Request {
    pub path: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Response {
    pub body: String,
}

#[derive(Debug)]
pub struct RouteError(pub String);

impl std::fmt::Display for RouteError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for RouteError {}

#[derive(Debug, Clone, Default)]
pub struct RouteBuilder {
    path: String,
}

impl RouteBuilder {
    pub fn new(path: String) -> Self {
        Self { path }
    }

    pub fn path(&self) -> String {
        self.path.clone()
    }
}

pub trait Handler: Send + Sync {
    fn call(
        &self,
        request: Request,
    ) -> Pin<Box<dyn Future<Output = Result<Response, Box<dyn Error + Send + Sync>>> + Send + '_>>;
}

#[derive(Default)]
pub struct App {
    routes: BTreeMap<String, Arc<dyn Handler>>,
    address: String,
}

impl App {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn config(&mut self, host: String, port: u16) -> Result<(), RouteError> {
        if host.is_empty() {
            return Err(RouteError("host must not be empty".to_owned()));
        }
        self.address = format!("{host}:{port}");
        Ok(())
    }

    pub fn route(&mut self, path: String, handler: Arc<dyn Handler>) -> Result<(), RouteError> {
        if !path.starts_with('/') {
            return Err(RouteError(format!("path `{path}` must start with `/`")));
        }
        self.routes.insert(path, handler);
        Ok(())
    }

    pub fn mount(&mut self, builder: RouteBuilder, handler: Arc<dyn Handler>) -> Result<(), RouteError> {
        self.route(builder.path, handler)
    }

    /// Calls every route once and fails with the first handler error.
    pub async fn run(self) -> Result<(), RouteError> {
        for (path, handler) in &self.routes {
            let response = handler
                .call(Request { path: path.clone() })
                .await
                .map_err(|error| RouteError(error.to_string()))?;
            if response.body != *path {
                return Err(RouteError(format!("unexpected body `{}` for `{path}`", response.body)));
            }
        }
        Ok(())
    }
}
