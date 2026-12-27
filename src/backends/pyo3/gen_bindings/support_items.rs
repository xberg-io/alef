use crate::codegen::builder::RustFileBuilder;
use crate::codegen::shared::{format_crate_attributes, format_extra_clippy_allows};
use crate::core::ir::ErrorDef;

pub(super) fn add_generated_module_attributes(
    builder: &mut RustFileBuilder,
    extras: &[String],
    crate_attributes: &[String],
) {
    // docs, and numeric casts are intentional FFI conversions.
    builder.add_inner_attribute("allow(missing_docs)");
    builder.add_inner_attribute("allow(deprecated, dead_code, unused_imports, unused_variables)");
    builder.add_inner_attribute(
        "allow(clippy::default_trait_access, clippy::cast_possible_wrap, clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::just_underscores_and_digits, clippy::unused_unit, clippy::let_unit_value, clippy::needless_borrow, clippy::too_many_arguments, clippy::map_identity, clippy::unnecessary_cast, clippy::unwrap_or_default, clippy::derivable_impls, clippy::redundant_field_names, clippy::needless_borrows_for_generic_args, clippy::unnecessary_fallible_conversions, clippy::useless_conversion, clippy::arc_with_non_send_sync, clippy::collapsible_if, clippy::clone_on_copy, clippy::should_implement_trait)",
    );
    builder.add_inner_attribute(
        "allow(clippy::unsafe_derive_deserialize, clippy::must_use_candidate, clippy::return_self_not_must_use, clippy::use_self, clippy::missing_const_for_fn, clippy::missing_errors_doc, clippy::needless_pass_by_value, clippy::doc_markdown, clippy::derive_partial_eq_without_eq, clippy::uninlined_format_args, clippy::redundant_clone, clippy::implicit_clone, clippy::redundant_closure_for_method_calls, clippy::wildcard_imports, clippy::option_if_let_else, clippy::too_many_lines)",
    );
    builder.add_inner_attribute("allow(clippy::multiple_unsafe_ops_per_block)");
    builder.add_inner_attribute("allow(unsafe_code)");
    if let Some(extra_attr) = format_extra_clippy_allows(extras, builder.inner_attributes_text()) {
        builder.add_inner_attribute(&extra_attr);
    }
    for attribute in format_crate_attributes(crate_attributes) {
        builder.add_inner_attribute(&attribute);
    }
}

pub(super) fn add_py_visitor_ref(builder: &mut RustFileBuilder) {
    builder.add_item(
        r#"
/// Wrapper for trait visitor types (`Py<PyAny>`) that implements Clone.
///
/// `Py<PyAny>` is not Clone. This wrapper uses `Arc<Py<PyAny>>` internally for cheap cloning.
/// The .inner field is public for compatibility with generated code that needs to access
/// the underlying `Py<PyAny>` for trait dispatch.
#[derive(Debug)]
pub struct PyVisitorRef {
    pub inner: std::sync::Arc<pyo3::Py<pyo3::PyAny>>,
}

impl Clone for PyVisitorRef {
    fn clone(&self) -> Self {
        PyVisitorRef {
            inner: std::sync::Arc::clone(&self.inner),
        }
    }
}

impl From<pyo3::Py<pyo3::PyAny>> for PyVisitorRef {
    fn from(visitor: pyo3::Py<pyo3::PyAny>) -> Self {
        PyVisitorRef {
            inner: std::sync::Arc::new(visitor),
        }
    }
}

impl<'a, 'py> pyo3::FromPyObject<'a, 'py> for PyVisitorRef {
    type Error = pyo3::PyErr;

    fn extract(ob: pyo3::Borrowed<'a, 'py, pyo3::PyAny>) -> pyo3::PyResult<Self> {
        Ok(PyVisitorRef {
            inner: std::sync::Arc::new(ob.to_owned().unbind()),
        })
    }
}

impl<'py> pyo3::conversion::IntoPyObject<'py> for PyVisitorRef {
    type Target = pyo3::PyAny;
    type Output = pyo3::Bound<'py, pyo3::PyAny>;
    type Error = std::convert::Infallible;

    fn into_pyobject(self, py: pyo3::Python<'py>) -> Result<Self::Output, Self::Error> {
        Ok((*self.inner).bind(py).clone())
    }
}
"#,
    );
}

/// Emit the byte payload wrapper the generated DTOs and free functions use for `TypeRef::Bytes`.
///
/// A Python `bytes` argument extracts into `PyBackedBytes` without copying; only a core parameter
/// that owns its bytes turns that borrow into a `Vec<u8>`. The wrapper also carries an owned
/// `Vec<u8>` variant so core→binding conversion, `Default` and serde deserialization can produce
/// one without a live Python token, and converting that variant back into the core moves the
/// allocation instead of copying it.
pub(super) fn add_py_backed_bytes(builder: &mut RustFileBuilder) {
    builder.add_item(
        r#"
/// Byte payload crossing the Python boundary.
///
/// The `Python` variant wraps `PyBackedBytes`, which borrows a Python `bytes` object (or its
/// read-only snapshot) instead of copying it; this is the variant every input field receives.
/// The owned variant covers values the core hands back and serde input, where no Python object
/// exists. Both variants are `Send`; the Python variant keeps the bytes object alive by reference
/// count, so storing it in a frozen pyclass is sound. `Deref<Target = [u8]>` lets a borrowed core
/// signature (`&[u8]`) take it without a copy; `Vec<u8>` is produced only where the core actually
/// needs owned bytes, and an owned value moves rather than copying again.
#[derive(Clone, Debug)]
pub enum AlefPyBytes {
    Python(pyo3::pybacked::PyBackedBytes),
    Owned(Vec<u8>),
}

impl AlefPyBytes {
    pub fn as_slice(&self) -> &[u8] {
        self
    }

    pub fn to_vec(&self) -> Vec<u8> {
        self.as_slice().to_vec()
    }
}

impl Default for AlefPyBytes {
    fn default() -> Self {
        AlefPyBytes::Owned(Vec::new())
    }
}

impl std::ops::Deref for AlefPyBytes {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        match self {
            AlefPyBytes::Python(bytes) => bytes,
            AlefPyBytes::Owned(bytes) => bytes,
        }
    }
}

impl AsRef<[u8]> for AlefPyBytes {
    fn as_ref(&self) -> &[u8] {
        self
    }
}

impl From<Vec<u8>> for AlefPyBytes {
    fn from(bytes: Vec<u8>) -> Self {
        // Move the allocation: core->binding conversion already owns this vector, so wrapping it
        // through `Arc::from` would copy the whole payload (#1040).
        AlefPyBytes::Owned(bytes)
    }
}

impl From<&[u8]> for AlefPyBytes {
    fn from(bytes: &[u8]) -> Self {
        AlefPyBytes::Owned(bytes.to_vec())
    }
}

impl From<&Vec<u8>> for AlefPyBytes {
    fn from(bytes: &Vec<u8>) -> Self {
        AlefPyBytes::from(bytes.as_slice())
    }
}

impl From<pyo3::pybacked::PyBackedBytes> for AlefPyBytes {
    fn from(bytes: pyo3::pybacked::PyBackedBytes) -> Self {
        AlefPyBytes::Python(bytes)
    }
}

impl From<AlefPyBytes> for Vec<u8> {
    fn from(bytes: AlefPyBytes) -> Self {
        match bytes {
            // An input field borrowed the interpreter's buffer; the core owns its bytes, so this
            // single copy is unavoidable.
            AlefPyBytes::Python(bytes) => bytes.to_vec(),
            // A core-produced value already owns its allocation: move it (#1040).
            AlefPyBytes::Owned(bytes) => bytes,
        }
    }
}

impl<'a, 'py> pyo3::FromPyObject<'a, 'py> for AlefPyBytes {
    type Error = <pyo3::pybacked::PyBackedBytes as pyo3::FromPyObject<'a, 'py>>::Error;

    fn extract(obj: pyo3::Borrowed<'a, 'py, pyo3::PyAny>) -> Result<Self, Self::Error> {
        <pyo3::pybacked::PyBackedBytes as pyo3::FromPyObject<'a, 'py>>::extract(obj).map(AlefPyBytes::Python)
    }
}

impl<'py> pyo3::IntoPyObject<'py> for AlefPyBytes {
    type Target = pyo3::types::PyBytes;
    type Output = pyo3::Bound<'py, pyo3::types::PyBytes>;
    type Error = std::convert::Infallible;

    fn into_pyobject(self, py: pyo3::Python<'py>) -> Result<Self::Output, Self::Error> {
        match self {
            AlefPyBytes::Python(bytes) => bytes.into_pyobject(py),
            AlefPyBytes::Owned(bytes) => Ok(pyo3::types::PyBytes::new(py, &bytes)),
        }
    }
}

impl<'py> pyo3::IntoPyObject<'py> for &AlefPyBytes {
    type Target = pyo3::types::PyBytes;
    type Output = pyo3::Bound<'py, pyo3::types::PyBytes>;
    type Error = std::convert::Infallible;

    fn into_pyobject(self, py: pyo3::Python<'py>) -> Result<Self::Output, Self::Error> {
        match self {
            AlefPyBytes::Python(bytes) => bytes.into_pyobject(py),
            AlefPyBytes::Owned(bytes) => Ok(pyo3::types::PyBytes::new(py, bytes)),
        }
    }
}

impl serde::Serialize for AlefPyBytes {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_bytes(self.as_slice())
    }
}

impl<'de> serde::Deserialize<'de> for AlefPyBytes {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        <Vec<u8> as serde::Deserialize<'de>>::deserialize(deserializer).map(AlefPyBytes::from)
    }
}
"#,
    );
}

pub(super) fn add_worker_offload(builder: &mut RustFileBuilder) {
    builder.add_item(&crate::codegen::worker_offload::helper_source());
}

pub(super) fn add_json_helpers(builder: &mut RustFileBuilder) {
    builder.add_item(
        r#"
mod alef_json_str {
    use serde::{Deserialize, Deserializer};
    use serde_json::Value;
    pub fn deserialize<'de, D>(deserializer: D) -> Result<String, D::Error>
    where
        D: Deserializer<'de>,
    {
        let v = Value::deserialize(deserializer)?;
        Ok(match v {
            Value::String(s) => s,
            other => other.to_string(),
        })
    }
}

mod alef_json_str_opt {
    use serde::{Deserialize, Deserializer};
    use serde_json::Value;
    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let v: Option<Value> = Option::deserialize(deserializer)?;
        Ok(v.and_then(|val| match val {
            Value::Null => None,
            Value::String(s) => Some(s),
            other => Some(other.to_string()),
        }))
    }
}
"#,
    );
}

pub(super) fn add_error_converters(
    builder: &mut RustFileBuilder,
    errors: &[ErrorDef],
    core_import: &str,
    preserve_host_error: bool,
    has_registry_wrappers: bool,
) {
    if preserve_host_error && (!errors.is_empty() || has_registry_wrappers) {
        builder.add_item(&crate::backends::pyo3::template_env::render(
            "trait_bridge/error_source.jinja",
            crate::alef_context! { has_registry_wrappers => has_registry_wrappers },
        ));
    }
    if let Some(dispatch) = crate::codegen::error_gen::gen_pyo3_error_dispatch(errors, core_import) {
        builder.add_item(&dispatch);
    }
    for error in errors {
        builder.add_item(&crate::codegen::error_gen::gen_pyo3_error_converter_with_host_source(
            error,
            core_import,
            preserve_host_error,
        ));
        // Emit #[pymethods] impl block when the error exposes introspection methods.
        // The impl adds #[getter] properties that read from the exception args tuple
        let methods_impl = crate::codegen::error_gen::gen_pyo3_error_methods_impl(error);
        if !methods_impl.is_empty() {
            builder.add_item(&methods_impl);
        }
    }
}
