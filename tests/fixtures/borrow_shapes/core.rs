//! Borrowed parameter shapes every Rust binding lends: a function, fallible function, async function,
//! method and associated function for each.

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Input {
    pub size: u32,
}

#[derive(Clone)]
pub struct Client {
    size: u32,
}

pub fn plain_ref_vec(_value: &Vec<Input>) -> u32 {
    0
}

pub fn try_ref_vec(_value: &Vec<Input>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_ref_vec(_value: &Vec<Input>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_chars(_value: &[&char]) -> u32 {
    0
}

pub fn try_chars(_value: &[&char]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_chars(_value: &[&char]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_strings(_value: &[&String]) -> u32 {
    0
}

pub fn try_strings(_value: &[&String]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_strings(_value: &[&String]) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_vec_chars(_value: &Vec<&char>) -> u32 {
    0
}

pub fn try_vec_chars(_value: &Vec<&char>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_vec_chars(_value: &Vec<&char>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_vec_strings(_value: &Vec<&String>) -> u32 {
    0
}

pub fn try_vec_strings(_value: &Vec<&String>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_vec_strings(_value: &Vec<&String>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_opt_chars(_value: Option<&[&char]>) -> u32 {
    0
}

pub fn try_opt_chars(_value: Option<&[&char]>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_opt_chars(_value: Option<&[&char]>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_opt_strings(_value: Option<&[&String]>) -> u32 {
    0
}

pub fn try_opt_strings(_value: Option<&[&String]>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_opt_strings(_value: Option<&[&String]>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub fn plain_opt_vec_strings(_value: Option<&Vec<&String>>) -> u32 {
    0
}

pub fn try_opt_vec_strings(_value: Option<&Vec<&String>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

pub async fn later_opt_vec_strings(_value: Option<&Vec<&String>>) -> Result<u32, std::io::Error> {
    Ok(0)
}

impl Client {
    pub fn open() -> Client {
        Client { size: 0 }
    }

    pub fn method_ref_vec(&self, _value: &Vec<Input>) -> u32 {
        self.size
    }

    pub fn static_ref_vec(_value: &Vec<Input>) -> u32 {
        0
    }

    pub fn method_chars(&self, _value: &[&char]) -> u32 {
        self.size
    }

    pub fn static_chars(_value: &[&char]) -> u32 {
        0
    }

    pub fn method_strings(&self, _value: &[&String]) -> u32 {
        self.size
    }

    pub fn static_strings(_value: &[&String]) -> u32 {
        0
    }

    pub fn method_vec_chars(&self, _value: &Vec<&char>) -> u32 {
        self.size
    }

    pub fn static_vec_chars(_value: &Vec<&char>) -> u32 {
        0
    }

    pub fn method_vec_strings(&self, _value: &Vec<&String>) -> u32 {
        self.size
    }

    pub fn static_vec_strings(_value: &Vec<&String>) -> u32 {
        0
    }

    pub fn method_opt_chars(&self, _value: Option<&[&char]>) -> u32 {
        self.size
    }

    pub fn static_opt_chars(_value: Option<&[&char]>) -> u32 {
        0
    }

    pub fn method_opt_strings(&self, _value: Option<&[&String]>) -> u32 {
        self.size
    }

    pub fn static_opt_strings(_value: Option<&[&String]>) -> u32 {
        0
    }

    pub fn method_opt_vec_strings(&self, _value: Option<&Vec<&String>>) -> u32 {
        self.size
    }

    pub fn static_opt_vec_strings(_value: Option<&Vec<&String>>) -> u32 {
        0
    }
}
