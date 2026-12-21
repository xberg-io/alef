pub(crate) fn gen_tokio_runtime() -> String {
    crate::backends::php::template_env::render("php_runtime.rs.jinja", crate::alef_context! {})
        .trim_end()
        .to_string()
}
