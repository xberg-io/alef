//! Trait bridge functions that borrow opaque handles beside the bridge.

/// Has no `&mut self` method, so bindings hold it in a plain `Arc`.
pub struct Gauge {
    level: u32,
}

impl Gauge {
    pub fn level(&self) -> u32 {
        self.level
    }
    pub fn read_counter(&self, counter: &Counter) -> u32 {
        counter.hits + self.level
    }
    pub fn read_maybe_counter(&self, counter: Option<&Counter>) -> u32 {
        counter.map_or(self.level, |counter| counter.hits)
    }
    pub fn read_maybe_gauge(&self, other: Option<&Gauge>) -> u32 {
        other.map_or(self.level, |other| other.level)
    }
}

/// Has a `&mut self` method, so bindings hold it in an `Arc<Mutex<_>>`.
#[derive(Clone)]
pub struct Counter {
    hits: u32,
}

impl Counter {
    pub fn bump(&mut self) -> u32 {
        self.hits += 1;
        self.hits
    }
    pub fn hits(&self) -> u32 {
        self.hits
    }
    pub fn plus(&self, other: &Counter) -> u32 {
        self.hits * 100 + other.hits
    }
    pub fn plus_maybe(&self, other: Option<&Counter>) -> u32 {
        self.hits * 100 + other.map_or(0, |other| other.hits)
    }
    pub fn absorb(&mut self, other: &Counter) {
        self.hits += other.hits;
    }
    pub fn absorb_maybe(&mut self, other: Option<&Counter>) -> u32 {
        self.hits += other.map_or(0, |other| other.hits);
        self.hits
    }
    pub fn merge(self, other: &Counter) -> u32 {
        self.hits * 100 + other.hits
    }
}

/// Has an async method beside a `&mut self` one, so synchronous exports must not wait for it.
pub struct Tally {
    count: u32,
}

impl Tally {
    pub fn add(&mut self) -> u32 {
        self.count += 1;
        self.count
    }
    pub async fn settle(&self) -> u32 {
        self.count
    }
    pub fn plus(&self, other: &Tally) -> u32 {
        self.count * 100 + other.count
    }
    pub fn absorb(&mut self, other: &Tally) {
        self.count += other.count;
    }
    pub fn count_with(&self, counter: &Counter) -> u32 {
        self.count + counter.hits
    }
}

pub fn open_tally() -> Tally {
    Tally { count: 0 }
}

pub fn tally_peek(tally: &Tally) -> u32 {
    tally.count
}

pub fn tally_total(left: &Tally, right: Option<&Tally>) -> u32 {
    left.count + right.map_or(0, |right| right.count)
}

pub fn mixed(counter: &Counter, tally: &Tally) -> u32 {
    counter.hits * 100 + tally.count
}

pub fn mixed_back(tally: &Tally, counter: &Counter) -> u32 {
    tally.count * 100 + counter.hits
}

/// One parameter name ends with the other.
pub fn pair(other: &Counter, another: &Counter) -> u32 {
    other.hits * 100 + another.hits
}

pub type SharedGauge = std::sync::Arc<Gauge>;

pub fn open_gauge() -> Gauge {
    Gauge { level: 7 }
}

pub fn open_counter() -> Counter {
    Counter { hits: 0 }
}

pub fn peek(counter: &Counter) -> u32 {
    counter.hits
}

pub fn peek_maybe(counter: Option<&Counter>) -> u32 {
    counter.map_or(0, |counter| counter.hits)
}

pub fn total(left: &Counter, right: &Counter) -> u32 {
    left.hits + right.hits
}

pub fn total_maybe(left: &Counter, right: Option<&Counter>) -> u32 {
    left.hits * 100 + right.map_or(0, |right| right.hits)
}

pub fn gauge_of(gauge: &Gauge) -> u32 {
    gauge.level
}

pub fn gauge_of_maybe(gauge: Option<&Gauge>) -> u32 {
    gauge.map_or(0, |gauge| gauge.level)
}

pub fn gauge_of_alias(gauge: Option<&SharedGauge>) -> u32 {
    gauge.map_or(0, |gauge| gauge.level)
}

#[derive(Debug)]
pub struct RenderError(pub String);
impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for RenderError {}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct NodeContext {
    pub name: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub enum VisitResult {
    #[default]
    Continue,
    Skip,
}

pub trait Visitor: std::fmt::Debug + Send {
    fn visit_node(&mut self, _ctx: &NodeContext) -> VisitResult {
        VisitResult::Continue
    }
}
pub type VisitorHandle = std::sync::Arc<std::sync::Mutex<dyn Visitor>>;

pub fn render(counter: &Counter, gauge: Option<&Gauge>, visitor: Option<VisitorHandle>) -> Result<u32, RenderError> {
    Ok(counter.hits + gauge.map_or(0, |gauge| gauge.level) + u32::from(visitor.is_some()))
}
pub fn render_pair(
    left: &Counter,
    right: Option<&Counter>,
    tally: &Tally,
    visitor: Option<VisitorHandle>,
) -> Result<Gauge, RenderError> {
    let _ = visitor;
    Ok(Gauge {
        level: left.hits + right.map_or(0, |right| right.hits) + tally.count,
    })
}
pub fn root_context() -> NodeContext {
    NodeContext::default()
}
