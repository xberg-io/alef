#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Calc {
    pub base: u32,
}

impl Calc {
    pub fn add(&self, a: Option<u32>, b: u32) -> u32 {
        self.base + a.unwrap_or(100) + b
    }

    pub fn keywords(&self, from: u32, class: u32, lambda: Option<u32>) -> u32 {
        self.base + from + class + lambda.unwrap_or(0)
    }

    pub fn of(from: u32) -> u32 {
        from
    }
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Off,
    Range { from: u32, to: Option<u32> },
}

impl Mode {
    pub fn add(&self, a: Option<u32>, b: u32) -> u32 {
        a.unwrap_or(100) + b
    }

    pub fn keywords(&self, from: u32) -> u32 {
        from
    }
}

pub fn make_calc(base: u32) -> Calc {
    Calc { base }
}

pub fn shift(from: u32, class: Option<u32>) -> u32 {
    from + class.unwrap_or(0)
}
