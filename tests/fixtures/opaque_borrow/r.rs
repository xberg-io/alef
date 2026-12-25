#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Options {
    pub scale: u32,
}

/// An optional DTO beside handles goes through the JSON-bridged wrapper.
pub fn scaled(counter: &Counter, gauge: Option<&Gauge>, options: Option<Options>) -> u32 {
    (counter.hits + gauge.map_or(0, |gauge| gauge.level)) * options.map_or(1, |options| options.scale)
}

impl Gauge {
    pub fn higher(left: &Gauge, right: Option<&Gauge>) -> u32 {
        right.map_or(left.level, |right| right.level.max(left.level))
    }
    pub async fn later(&self, other: &Gauge) -> u32 {
        self.level + other.level
    }
}

pub async fn later_gauge(gauge: &Gauge, other: Option<&Gauge>) -> u32 {
    gauge.level + other.map_or(0, |other| other.level)
}
