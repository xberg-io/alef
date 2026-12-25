pub struct Feed {
    items: u32,
}

impl Feed {
    pub async fn push(&mut self) -> u32 {
        self.items += 1;
        self.items
    }
    pub fn items(&self) -> u32 {
        self.items
    }
    pub fn plus(&self, other: &Feed) -> u32 {
        self.items * 100 + other.items
    }
}

pub fn open_feed() -> Feed {
    Feed { items: 0 }
}

pub fn feed_total(left: &Feed, right: Option<&Feed>) -> u32 {
    left.items + right.map_or(0, |right| right.items)
}

pub async fn feed_later(feed: &Feed) -> u32 {
    feed.items()
}
pub async fn feed_later_pair(left: &Feed, right: Option<&Feed>, counter: &Counter) -> u32 {
    left.items() + right.map_or(0, |right| right.items()) + counter.hits
}
#[allow(unused_variables)]
pub fn feed_reset(feed: &mut Feed) {}
#[allow(unused_variables)]
pub async fn feed_reset_later(feed: &mut Feed, counter: Option<&Counter>) {}
pub fn feed_maybe(feed: Option<&Feed>, counter: &Counter) -> u32 {
    feed.map_or(counter.hits, |feed| feed.items())
}
impl Feed {
    pub async fn later_plus(&self, other: &Feed) -> u32 {
        self.items() + other.items()
    }
}
impl Gauge {
    pub fn read_feed(&self, feed: &Feed) -> u32 {
        feed.items()
    }
    pub async fn later_feed(&self, feed: Option<&Feed>) -> u32 {
        feed.map_or(0, |feed| feed.items())
    }
}
