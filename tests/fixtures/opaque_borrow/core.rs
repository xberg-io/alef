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
