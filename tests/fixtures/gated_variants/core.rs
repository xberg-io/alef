#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    #[cfg(feature = "turbo")]
    #[default]
    Turbo,
    #[cfg_attr(not(feature = "turbo"), default)]
    Fast,
    Slow,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Dot,
    Circle {
        radius: u32,
    },
    #[cfg(feature = "turbo")]
    Sphere {
        radius: u32,
    },
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub mode: Mode,
    pub shape: Shape,
}

pub fn run(mode: Mode) -> Mode {
    mode
}

pub fn reshape(shape: Shape) -> Shape {
    shape
}

pub fn configure(settings: Settings) -> Settings {
    settings
}

/// A defaultable DTO behind an optional parameter.
pub fn tail(prefix: Option<String>, settings: Settings) -> Mode {
    let _ = prefix;
    settings.mode
}
