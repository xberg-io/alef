//! Returns of a unit enum that derives neither serde nor `Debug`.

#[derive(Clone)]
pub enum Wire {
    FirstChoice,
    Second,
}

#[derive(Clone)]
pub struct Source {
    #[allow(dead_code)] // Private, so the binding treats `Source` as opaque ~keep
    size: u32,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Input {
    pub size: u32,
}

pub fn wire() -> Wire {
    Wire::Second
}

pub fn try_wire() -> Result<Wire, std::io::Error> {
    Ok(Wire::Second)
}

pub fn wire_of(_input: &Input) -> Wire {
    Wire::Second
}

pub fn try_wire_of(_input: &Input) -> Result<Wire, std::io::Error> {
    Ok(Wire::Second)
}

pub async fn later_wire() -> Wire {
    Wire::Second
}

pub async fn later_try_wire() -> Result<Wire, std::io::Error> {
    Ok(Wire::Second)
}

impl Source {
    pub fn open() -> Source {
        Source { size: 0 }
    }

    pub fn wire(&self) -> Wire {
        Wire::Second
    }

    pub fn try_wire(&self) -> Result<Wire, std::io::Error> {
        Ok(Wire::Second)
    }

    pub fn wire_of(&self, _input: &Input) -> Wire {
        Wire::Second
    }

    pub fn try_wire_of(&self, _input: &Input) -> Result<Wire, std::io::Error> {
        Ok(Wire::Second)
    }

    pub fn static_wire() -> Wire {
        Wire::Second
    }

    pub async fn later_wire(&self) -> Wire {
        Wire::Second
    }
}
