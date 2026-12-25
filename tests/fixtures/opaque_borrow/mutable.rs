// `&mut T` handles.
pub fn reset(counter: &mut Counter) {
    counter.hits = 0;
}
pub fn reset_maybe(counter: Option<&mut Counter>) -> u32 {
    counter.map_or(0, |counter| counter.hits)
}
pub fn drain_beside(counter: &mut Counter, gauge: &Gauge) -> u32 {
    counter.hits + gauge.level
}
pub fn drain_tally(tally: &mut Tally, counter: &Counter) -> u32 {
    tally.count + counter.hits
}
pub async fn reset_later(counter: &mut Counter) {
    counter.hits = 0;
}
pub async fn reset_maybe_later(counter: Option<&mut Counter>, gauge: &Gauge) -> u32 {
    counter.map_or(gauge.level, |counter| counter.hits)
}
impl Gauge {
    pub async fn drain_later(&self, counter: &mut Counter) -> u32 {
        counter.hits
    }
}
impl Gauge {
    pub fn drain(&self, counter: &mut Counter) -> u32 {
        counter.hits
    }
}
