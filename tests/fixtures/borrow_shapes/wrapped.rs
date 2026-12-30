//! Borrows wrapped in a pointer or `Option`, slices of references and `'static` borrows.

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Input {
    pub size: u32,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    Fast,
    Slow,
}

pub fn boxed_mode(_value: &Box<Mode>) -> u32 {
    0
}

pub fn mode_refs(_value: &[&Mode]) -> u32 {
    0
}

pub fn optional_mode(_value: &Option<Mode>) -> u32 {
    0
}

#[derive(Clone)]
pub struct Client {
    #[allow(dead_code)] // Private, so the binding treats `Client` as opaque ~keep
    size: u32,
}

pub fn plain_ref_slice(_value: &[&Input]) -> u32 {
    0
}

pub fn try_ref_slice(_value: &[&Input]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_ref_slice(_value: &[&Input]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_opt_ref_slice(_value: Option<&[&Input]>) -> u32 {
    0
}

pub fn try_opt_ref_slice(_value: Option<&[&Input]>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_opt_ref_slice(_value: Option<&[&Input]>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_opt_ref_vec(_value: Option<&Vec<Input>>) -> u32 {
    0
}

pub fn try_opt_ref_vec(_value: Option<&Vec<Input>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_opt_ref_vec(_value: Option<&Vec<Input>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_ref_option(_value: &Option<Input>) -> u32 {
    0
}

pub fn try_ref_option(_value: &Option<Input>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_ref_option(_value: &Option<Input>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_ref_box(_value: &Box<Input>) -> u32 {
    0
}

pub fn try_ref_box(_value: &Box<Input>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_ref_box(_value: &Box<Input>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_ref_arc(_value: &std::sync::Arc<Input>) -> u32 {
    0
}

pub fn try_ref_arc(_value: &std::sync::Arc<Input>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_ref_arc(_value: &std::sync::Arc<Input>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_opt_ref_box(_value: Option<&Box<Input>>) -> u32 {
    0
}

pub fn try_opt_ref_box(_value: Option<&Box<Input>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_opt_ref_box(_value: Option<&Box<Input>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_box_slice(_value: &[Box<Input>]) -> u32 {
    0
}

pub fn try_box_slice(_value: &[Box<Input>]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_box_slice(_value: &[Box<Input>]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_opt_ref_vec_of_ref(_value: Option<&Vec<&Input>>) -> u32 {
    0
}

pub fn try_opt_ref_vec_of_ref(_value: Option<&Vec<&Input>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_opt_ref_vec_of_ref(_value: Option<&Vec<&Input>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_arc_slice(_value: &[std::sync::Arc<Input>]) -> u32 {
    0
}

pub fn try_arc_slice(_value: &[std::sync::Arc<Input>]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_arc_slice(_value: &[std::sync::Arc<Input>]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_ref_option_vec(_value: &Option<Vec<Input>>) -> u32 {
    0
}

pub fn try_ref_option_vec(_value: &Option<Vec<Input>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_ref_option_vec(_value: &Option<Vec<Input>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_static_chars(_value: &'static [char]) -> u32 {
    0
}

pub fn try_static_chars(_value: &'static [char]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_static_chars(_value: &'static [char]) -> Result<u32, std::io::Error> {
    Ok(0)
}

impl Client {
    pub fn open() -> Client {
        Client { size: 0 }
    }

    pub fn method_ref_slice(&self, _value: &[&Input]) -> u32 {
        self.size
    }

    pub fn static_ref_slice(_value: &[&Input]) -> u32 {
        0
    }

    pub fn method_opt_ref_slice(&self, _value: Option<&[&Input]>) -> u32 {
        self.size
    }

    pub fn static_opt_ref_slice(_value: Option<&[&Input]>) -> u32 {
        0
    }

    pub fn method_opt_ref_vec(&self, _value: Option<&Vec<Input>>) -> u32 {
        self.size
    }

    pub fn static_opt_ref_vec(_value: Option<&Vec<Input>>) -> u32 {
        0
    }

    pub fn method_ref_option(&self, _value: &Option<Input>) -> u32 {
        self.size
    }

    pub fn static_ref_option(_value: &Option<Input>) -> u32 {
        0
    }

    pub fn method_ref_box(&self, _value: &Box<Input>) -> u32 {
        self.size
    }

    pub fn static_ref_box(_value: &Box<Input>) -> u32 {
        0
    }

    pub fn method_ref_arc(&self, _value: &std::sync::Arc<Input>) -> u32 {
        self.size
    }

    pub fn static_ref_arc(_value: &std::sync::Arc<Input>) -> u32 {
        0
    }

    pub fn method_opt_ref_box(&self, _value: Option<&Box<Input>>) -> u32 {
        self.size
    }

    pub fn static_opt_ref_box(_value: Option<&Box<Input>>) -> u32 {
        0
    }

    pub fn method_box_slice(&self, _value: &[Box<Input>]) -> u32 {
        self.size
    }

    pub fn static_box_slice(_value: &[Box<Input>]) -> u32 {
        0
    }

    pub fn method_static_chars(&self, _value: &'static [char]) -> u32 {
        self.size
    }

    pub fn static_static_chars(_value: &'static [char]) -> u32 {
        0
    }

    pub fn method_opt_ref_vec_of_ref(&self, _value: Option<&Vec<&Input>>) -> u32 {
        self.size
    }

    pub fn static_opt_ref_vec_of_ref(_value: Option<&Vec<&Input>>) -> u32 {
        0
    }

    pub fn method_arc_slice(&self, _value: &[std::sync::Arc<Input>]) -> u32 {
        self.size
    }

    pub fn static_arc_slice(_value: &[std::sync::Arc<Input>]) -> u32 {
        0
    }

    pub fn method_ref_option_vec(&self, _value: &Option<Vec<Input>>) -> u32 {
        self.size
    }

    pub fn static_ref_option_vec(_value: &Option<Vec<Input>>) -> u32 {
        0
    }
}
