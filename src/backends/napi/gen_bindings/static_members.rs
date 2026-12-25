//! Makes the static members of exported classes replaceable from JavaScript.
//!
//! napi-derive defines a static method or factory as non-configurable and non-writable unless the
//! flag is written out. `binding.cjs` has to redefine each one to attach structured error properties
//! and to route an `AbortSignal`, and it cannot do either to a non-configurable property.

use super::type_stubs::native_exports::napi_options;
use anyhow::Context;
use syn::punctuated::Punctuated;
use syn::visit::Visit;
use syn::{Attribute, ImplItem, ItemImpl, Meta, Token};

const FLAG: &str = "configurable = true";

/// Write `configurable = true` on every static method and factory of the exported classes.
pub(super) fn make_configurable(source: &mut String) -> anyhow::Result<()> {
    if !source.contains("#[napi") {
        return Ok(());
    }
    let module = syn::parse_file(source).context("parsing generated NAPI bindings for static members")?;
    let mut statics = Statics::default();
    statics.visit_file(&module);
    if let Some(error) = statics.error {
        return Err(error);
    }
    // Inserting from the back keeps the earlier offsets valid.
    statics
        .insertions
        .sort_unstable_by_key(|(offset, _)| std::cmp::Reverse(*offset));
    for (offset, text) in statics.insertions {
        source.insert_str(offset, &text);
    }
    Ok(())
}

/// Text to insert into the parsed source, by byte offset.
#[derive(Default)]
struct Statics {
    insertions: Vec<(usize, String)>,
    error: Option<anyhow::Error>,
}

impl<'ast> Visit<'ast> for Statics {
    fn visit_item_impl(&mut self, block: &'ast ItemImpl) {
        if !block.attrs.iter().any(is_napi) {
            return;
        }
        for item in &block.items {
            let ImplItem::Fn(method) = item else { continue };
            if method.sig.receiver().is_some() {
                continue;
            }
            match insertion(&method.attrs) {
                Ok(edit) => self.insertions.extend(edit),
                Err(error) => self.error = Some(error),
            }
        }
    }
}

fn is_napi(attribute: &Attribute) -> bool {
    attribute
        .path()
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "napi")
}

/// The edit for one associated function, or `None` when it needs none.
fn insertion(attributes: &[Attribute]) -> anyhow::Result<Option<(usize, String)>> {
    let Some(attribute) = attributes.iter().find(|attribute| is_napi(attribute)) else {
        return Ok(None);
    };
    let options: Punctuated<Meta, Token![,]> = napi_options(attributes)?.unwrap_or_default();
    // Constructors and accessors are not function-valued static members; a written flag stands.
    let settled = options.iter().any(|option| {
        ["constructor", "getter", "setter", "configurable"]
            .iter()
            .any(|key| option.path().is_ident(key))
    });
    if settled {
        return Ok(None);
    }
    Ok(match &attribute.meta {
        Meta::Path(path) => path
            .segments
            .last()
            .map(|segment| (segment.ident.span().byte_range().end, format!("({FLAG})"))),
        Meta::List(list) => {
            let separator = if options.is_empty() || options.trailing_punct() {
                ""
            } else {
                ", "
            };
            let offset = list.delimiter.span().close().byte_range().start;
            Some((offset, format!("{separator}{FLAG}")))
        }
        Meta::NameValue(_) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::make_configurable;

    #[test]
    fn static_methods_and_factories_become_configurable() {
        let mut source = r#"
/// Café: a multi-byte character ahead of the edits keeps byte and character offsets apart.
#[napi]
impl JsWorker {
    #[napi]
    pub fn new() -> Self {
        Self
    }
    #[napi(js_name = "fromPath")]
    pub async fn from_path() -> Self {
        Self
    }
    #[napi(factory)]
    pub fn open() -> Self {
        Self
    }
    #[napi(constructor)]
    pub fn create() -> Self {
        Self
    }
    #[napi]
    pub fn run(&self) {}
}

#[napi]
pub fn free() {}
"#
        .to_string();
        let expected = source
            .replace(
                "#[napi]\n    pub fn new",
                "#[napi(configurable = true)]\n    pub fn new",
            )
            .replace("\"fromPath\")]", "\"fromPath\", configurable = true)]")
            .replace("#[napi(factory)]", "#[napi(factory, configurable = true)]");

        make_configurable(&mut source).expect("static members");
        assert_eq!(source, expected);

        make_configurable(&mut source).expect("static members");
        assert_eq!(source, expected, "a written flag is left alone");
    }
}
