#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[default]
    On,
    Off,
    #[cfg(feature = "extra")]
    Extra,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Holder {
    pub mode: Mode,
}

pub fn holder() -> Holder {
    Holder::default()
}
