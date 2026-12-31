#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Scheme {
    Http {
        scheme: String,
        #[serde(rename = "bearerFormat")]
        bearer_format: Option<String>,
        #[serde(alias = "token_url", alias = "tokenUrl")]
        token: Option<String>,
    },
    Anonymous,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", content = "body", rename_all = "lowercase", deny_unknown_fields)]
pub enum Adjacent {
    Sized {
        #[serde(alias = "length")]
        size: i32,
    },
    Named(String),
    Empty,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase", rename_all_fields = "camelCase", deny_unknown_fields)]
pub enum External {
    Sized {
        #[serde(alias = "length")]
        size: i32,
        max_size: Option<i32>,
    },
    #[serde(rename_all = "UPPERCASE")]
    Loud {
        level: i32,
    },
    Named(String),
    Empty,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Open {
    Sized { size: i32 },
}
