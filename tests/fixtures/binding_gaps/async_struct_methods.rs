#[derive(Debug)]
pub struct ShelfError;

impl std::fmt::Display for ShelfError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("shelf")
    }
}

impl std::error::Error for ShelfError {}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Shelf {
    pub label: String,
}

impl Shelf {
    pub async fn fetch(&self, suffix: String) -> String {
        format!("{}{suffix}", self.label)
    }

    pub async fn load(&self) -> Result<String, ShelfError> {
        Ok(self.label.clone())
    }

    pub async fn blank(label: String) -> Shelf {
        Shelf { label }
    }

    pub async fn parse(label: String) -> Result<Shelf, ShelfError> {
        Ok(Shelf { label })
    }

    pub fn describe(&self) -> String {
        self.label.clone()
    }
}
