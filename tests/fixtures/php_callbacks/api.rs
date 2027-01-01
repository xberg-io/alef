use std::sync::{Arc, Mutex};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{message}")]
    Plugin {
        message: String,
        #[source]
        source: Option<Box<dyn std::error::Error + Send + Sync>>,
    },
    #[error("unknown backend")]
    Unknown,
}

pub trait Plugin: Send + Sync {
    fn name(&self) -> &str;
    fn version(&self) -> String;
    fn initialize(&self) -> Result<(), Error>;
    fn shutdown(&self) -> Result<(), Error>;
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Document {
    pub title: String,
}

#[async_trait::async_trait]
pub trait Backend: Plugin {
    fn label(&self, input: &str) -> Result<String, Error>;
    async fn process(&self, data: &[u8]) -> Result<String, Error>;
    fn count(&self, values: Vec<String>) -> u32;
    fn describe(&self, document: &Document) -> Result<Document, Error>;
    fn priority(&self) -> i32 {
        5
    }
}

fn backend(name: &str) -> Result<Arc<dyn Backend>, Error> {
    crate::registry::get_backend_registry()
        .read()
        .get(name)
        .ok_or(Error::Unknown)
}

fn on_thread<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|scope| scope.spawn(work).join().expect("core thread"))
}

pub fn list_backends() -> Vec<String> {
    crate::registry::get_backend_registry().read().names()
}

pub fn run_label(name: &str, input: &str) -> Result<String, Error> {
    backend(name)?.label(input)
}

pub fn run_label_threaded(name: &str, input: &str) -> Result<String, Error> {
    let backend = backend(name)?;
    on_thread(|| backend.label(input))
}

pub fn run_label_parallel(name: &str, count: u32) -> Result<String, Error> {
    let backend = backend(name)?;
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..count)
            .map(|index| {
                let backend = &backend;
                scope.spawn(move || backend.label(&index.to_string()))
            })
            .collect();
        let mut labels = Vec::new();
        for worker in workers {
            labels.push(worker.join().expect("core thread")?);
        }
        Ok(labels.join(","))
    })
}

pub fn run_label_or_fallback(name: &str) -> Result<String, Error> {
    let backend = backend(name)?;
    Ok(on_thread(|| backend.label("x")).unwrap_or_else(|_| "fallback".to_owned()))
}

pub fn run_label_then_panic(name: &str) -> Result<String, Error> {
    backend(name)?.label("x")?;
    panic!("core panic after a callback");
}

pub async fn run_process(name: &str, data: &str) -> Result<String, Error> {
    let backend = backend(name)?;
    let data = data.as_bytes().to_vec();
    tokio::spawn(async move { backend.process(&data).await })
        .await
        .expect("core task")
}

pub fn run_count(name: &str) -> Result<u32, Error> {
    let backend = backend(name)?;
    Ok(on_thread(|| backend.count(vec!["a".to_owned(), "b".to_owned()])))
}

pub fn run_describe(name: &str, title: &str) -> Result<String, Error> {
    let backend = backend(name)?;
    let document = Document {
        title: title.to_owned(),
    };
    Ok(on_thread(|| backend.describe(&document))?.title)
}

pub fn run_priority(name: &str) -> Result<i32, Error> {
    Ok(backend(name)?.priority())
}

pub fn call_in_background(name: &str) -> Result<(), Error> {
    let backend = backend(name)?;
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(50));
        let outcome = backend.label("late").unwrap_or_else(|error| error.to_string());
        *BACKGROUND.lock().expect("background") = outcome;
    });
    Ok(())
}

pub fn background_result() -> String {
    BACKGROUND.lock().expect("background").clone()
}

static BACKGROUND: Mutex<String> = Mutex::new(String::new());

/// Not `Sync`, so a method on it cannot move off the PHP thread.
pub struct Local {
    calls: std::cell::Cell<u32>,
}

impl Local {
    pub fn label(&self, name: &str) -> Result<String, Error> {
        self.calls.set(self.calls.get() + 1);
        backend(name)?.label("local")
    }

    pub fn label_threaded(&self, name: &str) -> Result<String, Error> {
        run_label_threaded(name, "local")
    }

    pub fn count_threaded(&self, name: &str) -> Result<u32, Error> {
        run_count(name)
    }
}

pub fn local() -> Local {
    Local {
        calls: std::cell::Cell::new(0),
    }
}

/// A `&mut self` method makes its handle mutex-held.
#[derive(Clone)]
pub struct Counter {
    total: u32,
}

impl Counter {
    pub fn add(&mut self, name: &str) -> Result<u32, Error> {
        run_label_threaded(name, "add")?;
        self.total += 1;
        Ok(self.total)
    }

    pub async fn add_later(&mut self, name: &str) -> Result<u32, Error> {
        self.add(name)
    }

    pub fn total(&self) -> u32 {
        self.total
    }

    pub fn absorb(&mut self, other: &Counter) -> Result<(), Error> {
        self.total += other.total;
        Ok(())
    }
}

/// Streams through a streaming adapter, asking a backend for each item.
pub struct Source {
    names: u32,
}

impl Source {
    pub async fn events(&self) -> Result<futures_util::stream::BoxStream<'static, Result<String, Error>>, Error> {
        use futures_util::StreamExt;
        run_label("sample", "open")?;
        Ok(futures_util::stream::iter(0..self.names)
            .map(|index| run_label("sample", &index.to_string()))
            .boxed())
    }

    /// [`events`](Self::events), bound through a qualified path.
    pub async fn tail(&self) -> Result<futures_util::stream::BoxStream<'static, Result<String, Error>>, Error> {
        self.events().await
    }

    /// Bound through async adapters, by a method name and by a qualified path.
    pub async fn fetch(&self, name: &str) -> Result<String, Error> {
        run_label(name, "fetch")
    }

    pub async fn fetch_path(&self, name: &str) -> Result<String, Error> {
        run_label(name, "path")
    }

    /// Bound through async adapters that configure no return, one taking an owned `String`.
    pub async fn store(&self, name: String) -> Result<(), Error> {
        run_label(&name, "store").map(drop)
    }

    pub async fn touch(&self) {}

    /// Bound through sync adapters, on a mutex-held handle.
    pub fn peek(&self) -> u32 {
        self.names
    }

    pub fn describe(&self, name: String) -> Result<String, Error> {
        run_label(&name, "describe")
    }

    /// Makes the handle mutex-held, so opening a stream takes its lock.
    pub fn resize(&mut self, names: u32) {
        self.names = names;
    }
}

pub fn source() -> Source {
    Source { names: 2 }
}

pub fn counter() -> Counter {
    Counter { total: 0 }
}

pub fn read_counter(counter: &Counter) -> u32 {
    counter.total
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Context {
    pub depth: u32,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum Outcome {
    #[default]
    Continue,
    Skip,
    Custom(String),
}

pub trait Visitor: std::fmt::Debug + Send {
    fn visit_text(&mut self, _ctx: &Context, _text: &str) -> Outcome {
        Outcome::Continue
    }
}

pub type VisitorHandle = Arc<Mutex<dyn Visitor + Send>>;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub threaded: bool,
    #[serde(skip)]
    pub visitor: Option<VisitorHandle>,
}

impl Options {
    pub fn with_visitor(&self, visitor: Option<VisitorHandle>) -> Options {
        Options {
            threaded: self.threaded,
            visitor,
        }
    }
}

pub fn render(input: &str, options: Option<Options>) -> Result<String, Error> {
    let options = options.unwrap_or_default();
    let mut output = Vec::new();
    for word in input.split_whitespace() {
        let outcome = match &options.visitor {
            None => Outcome::Continue,
            Some(visitor) => {
                let visit = || {
                    let mut visitor = visitor.lock().expect("visitor");
                    visitor.visit_text(&Context { depth: 1 }, word)
                };
                if options.threaded { on_thread(visit) } else { visit() }
            }
        };
        match outcome {
            Outcome::Continue => output.push(word.to_owned()),
            Outcome::Skip => {}
            Outcome::Custom(text) => output.push(text),
        }
    }
    Ok(output.join(" "))
}
