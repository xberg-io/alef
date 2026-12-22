use super::*;
use crate::core::backend::GeneratedFile;
use std::path::PathBuf;

fn make_file(name: &str, content: &str) -> GeneratedFile {
    GeneratedFile {
        path: PathBuf::from(name),
        content: content.to_owned(),
        generated_header: false,
    }
}

mod cases_1;

mod cases_2;
