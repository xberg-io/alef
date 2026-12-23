#[derive(Clone, Default)]
pub struct Config {
    pub label: String,
}

#[derive(Clone, Default)]
pub struct Report {
    pub label: String,
}

#[derive(Clone, Default)]
pub struct Engine {
    config: Config,
}

impl Engine {
    pub fn new() -> Engine {
        Engine::default()
    }

    pub fn with_config(config: Config) -> Engine {
        Engine { config }
    }

    pub fn configuration(&self) -> Config {
        self.config.clone()
    }

    pub fn process(&self, source: String, config: Config) -> Report {
        Report {
            label: format!("{source}:{}", config.label),
        }
    }

    pub fn maybe(&self, config: Option<Config>) -> Option<Report> {
        config.map(|config| Report { label: config.label })
    }

    pub fn batch(&self, configs: Vec<Config>) -> Vec<Report> {
        configs
            .into_iter()
            .map(|config| Report { label: config.label })
            .collect()
    }

    pub async fn run(&self, config: Config) -> Report {
        Report { label: config.label }
    }

    pub fn name(&self) -> String {
        self.config.label.clone()
    }
}

pub fn engine() -> Engine {
    Engine::with_config(Config { label: "made".into() })
}
