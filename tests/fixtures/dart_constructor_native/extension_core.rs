/// The `alef` attribute is read by extraction and removed before the crate is compiled.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[alef(legacy_constructor_fields = ["url"])]
pub struct Response {
    pub url: String,
    #[serde(default)]
    pub limit: u64,
    #[serde(default)]
    pub width: usize,
}

pub fn describe(response: Response) -> String {
    format!("{} {} {}", response.url, response.limit, response.width)
}
