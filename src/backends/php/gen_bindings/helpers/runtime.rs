pub(crate) fn gen_tokio_runtime(callbacks: bool) -> String {
    let runtime = crate::backends::php::template_env::render("php_runtime.rs.jinja", crate::alef_context! {})
        .trim_end()
        .to_string();
    if !callbacks {
        return runtime;
    }
    let guard = crate::backends::php::template_env::render("php_runtime_host_stack.jinja", crate::alef_context! {});
    let outcome = crate::backends::php::template_env::render("php_runtime_outcome.rs.jinja", crate::alef_context! {});
    let runtime = runtime.replace("Ok(stacker::grow(", guard.trim_end());
    format!("{runtime}\n\n{}", outcome.trim_end())
}
