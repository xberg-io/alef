//! The service API files of one language: the backend's output, narrowed by `skip_languages` and
//! handed to the extensions.

use crate::codegen::generators::trait_bridge;
use crate::core::backend::{Backend, GeneratedFile};
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::extension::Extension;
use crate::core::ir::ApiSurface;
use crate::core::validation::ValidatedApiSurface;
use anyhow::Context as _;
use std::path::Path;

/// The native glue is Rust; every other service API file wraps it in the host language.
fn is_native_glue(file: &GeneratedFile) -> bool {
    file.path.extension().is_some_and(|extension| extension == "rs")
}

pub(super) fn generate_for_language(
    backend: &dyn Backend,
    api: ValidatedApiSurface<'_>,
    config: &ResolvedCrateConfig,
    config_path: Option<&Path>,
    language: Language,
) -> anyhow::Result<Vec<GeneratedFile>> {
    let mut files = backend.generate_service_api_checked(api, config)?;
    let wrappers = config.service_wrapper_surface(api.api(), language);
    if wrappers.is_some() {
        let narrowed = trait_bridge::validated_language_surface(&wrappers, api);
        files.retain(is_native_glue);
        let narrowed_files = backend.generate_service_api_checked(narrowed, config)?;
        files.extend(narrowed_files.into_iter().filter(|file| !is_native_glue(file)));
    }
    if let Some(config_path) = config_path {
        crate::with_extensions(|extensions| transform(extensions, api.api(), config_path, language, &mut files))?;
    }
    Ok(files)
}

fn transform(
    extensions: &[Box<dyn Extension>],
    api: &ApiSurface,
    config_path: &Path,
    language: Language,
    files: &mut Vec<GeneratedFile>,
) -> anyhow::Result<()> {
    let env = crate::core::template_env::TemplateEnv::new();
    for extension in extensions {
        let name = extension.name();
        let raw = crate::core::extension::read_extension_config(config_path, name)
            .with_context(|| format!("extension `{name}`: failed to read config from alef.toml"))?;
        let config = extension
            .parse_config(raw.as_ref())
            .with_context(|| format!("extension `{name}`: failed to parse config"))?;
        extension
            .transform_service_api_files(api, &config, language, files, &env)
            .with_context(|| format!("extension `{name}`: transform_service_api_files({language}) failed"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::extension::ExtensionConfig;

    struct AddMember;

    impl Extension for AddMember {
        fn name(&self) -> &str {
            "add_member"
        }

        fn transform_service_api_files(
            &self,
            _api: &ApiSurface,
            _config: &ExtensionConfig,
            language: Language,
            files: &mut Vec<GeneratedFile>,
            _env: &crate::core::template_env::TemplateEnv,
        ) -> anyhow::Result<()> {
            for file in files.iter_mut().filter(|_| language == Language::Java) {
                file.content.push_str("// member\n");
            }
            Ok(())
        }
    }

    #[test]
    fn extensions_rewrite_service_files() {
        let directory = tempfile::tempdir().expect("fixture directory");
        let config_path = directory.path().join("alef.toml");
        std::fs::write(&config_path, "").expect("configuration");
        let mut files = vec![GeneratedFile {
            path: "App.java".into(),
            content: "class App {}\n".to_owned(),
            generated_header: true,
        }];
        let extensions: Vec<Box<dyn Extension>> = vec![Box::new(AddMember)];

        transform(
            &extensions,
            &ApiSurface::default(),
            &config_path,
            Language::Java,
            &mut files,
        )
        .expect("transform");

        assert_eq!(files[0].content, "class App {}\n// member\n");
    }
}
