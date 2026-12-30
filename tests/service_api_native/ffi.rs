use crate::support::{Workspace, cargo, fixture, scaffold, standalone, write};
use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::{Path, PathBuf};

const DRIVER: &str = r#"
use sample_core_ffi::service::*;
use sample_core_ffi::*;
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

static OWNER: AtomicU64 = AtomicU64::new(0);
static REENTERED: AtomicUsize = AtomicUsize::new(0);
static RELEASED: AtomicUsize = AtomicUsize::new(0);

extern "C" fn release(_: *mut c_void) {
    RELEASED.fetch_add(1, Ordering::SeqCst);
}

/// A destructor may call back into the library, so it must not run under the handle's lock.
extern "C" fn reenter(_: *mut c_void) {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let owner = OWNER.load(Ordering::SeqCst);
        sample_app_register_route(owner, echo, free, std::ptr::null_mut(), c"/reentrant".as_ptr());
        sender.send(()).ok();
    });
    if receiver.recv_timeout(std::time::Duration::from_secs(5)).is_ok() {
        REENTERED.fetch_add(1, Ordering::SeqCst);
    }
}

extern "C" fn echo(_: *mut c_void, request: *const c_char) -> *mut c_char {
    let request = unsafe { CStr::from_ptr(request) }.to_str().unwrap();
    let path = request.split('"').nth(3).unwrap();
    CString::new(format!("{{\"body\":\"{path}\"}}")).unwrap().into_raw()
}

extern "C" fn fail(_: *mut c_void, _: *const c_char) -> *mut c_char {
    sample_service_set_handler_error(c"the database is gone".as_ptr());
    std::ptr::null_mut()
}

extern "C" fn free(response: *mut c_char) {
    drop(unsafe { CString::from_raw(response) });
}

fn last_error() -> String {
    // SAFETY: reads the last error this thread set.
    let context = unsafe { sample_last_error_context() };
    assert!(!context.is_null(), "no last error was set");
    unsafe { CStr::from_ptr(context) }.to_string_lossy().into_owned()
}

#[test]
fn service_registration_reports_errors_and_releases_contexts() {
    let context = std::ptr::null_mut();
    let app = sample_app_new();

    let ok = sample_app_register_route_with_context_free(app, echo, free, context, Some(release), c"/ok".as_ptr());
    assert_eq!(ok, 0);
    assert_eq!(RELEASED.load(Ordering::SeqCst), 0);

    let rejected = sample_app_register_route_with_context_free(app, echo, free, context, Some(release), c"no".as_ptr());
    assert_eq!(rejected, 1);
    assert_eq!(last_error(), "path `no` must start with `/`");
    assert_eq!(RELEASED.load(Ordering::SeqCst), 1);

    let null_path =
        sample_app_register_route_with_context_free(app, echo, free, context, Some(release), std::ptr::null());
    assert_eq!(null_path, 1);
    assert!(last_error().contains("path"), "{}", last_error());
    assert_eq!(RELEASED.load(Ordering::SeqCst), 2);

    let no_owner = sample_app_register_route_with_context_free(0, echo, free, context, Some(release), c"/x".as_ptr());
    assert_eq!(no_owner, 1);
    assert!(last_error().contains("handle"), "{}", last_error());
    assert_eq!(RELEASED.load(Ordering::SeqCst), 3);

    assert_eq!(sample_app_ep_run(app), 0);
    assert_eq!(RELEASED.load(Ordering::SeqCst), 4);

    let consumed = sample_app_register_route(app, echo, free, context, c"/late".as_ptr());
    assert_eq!(consumed, 1);
    assert!(last_error().contains("handle"), "{}", last_error());
    assert_eq!(sample_app_ep_run(app), 1);
    assert!(last_error().contains("handle"), "{}", last_error());
    OWNER.store(app, Ordering::SeqCst);
    let late = sample_app_register_route_with_context_free(app, echo, free, context, Some(reenter), c"/late".as_ptr());
    assert_eq!(late, 1);
    assert!(last_error().contains("handle"), "{}", last_error());
    assert_eq!(REENTERED.load(Ordering::SeqCst), 1, "released under the lock of a consumed service");
    sample_app_free(app);

    let refusing = sample_app_new();
    OWNER.store(refusing, Ordering::SeqCst);
    let refused =
        sample_app_register_route_with_context_free(refusing, echo, free, context, Some(reenter), c"no".as_ptr());
    assert_eq!(refused, 1);
    assert_eq!(last_error(), "path `no` must start with `/`");
    assert_eq!(REENTERED.load(Ordering::SeqCst), 2, "released under the lock by a rejected route");
    sample_app_free(refusing);

    let failing = sample_app_new();
    assert_eq!(sample_app_register_route(failing, fail, free, context, c"/ok".as_ptr()), 0);
    assert_eq!(sample_app_ep_run(failing), 1);
    assert_eq!(last_error(), "the database is gone");
    sample_app_free(failing);
}
"#;

#[test]
#[ignore = "requires cached Cargo dependencies"]
fn generated_ffi_service_compiles_and_reports_errors() {
    let workspace = Workspace::new("ffi");
    let root = workspace.path();
    let (api, mut config) = fixture(root, "");
    let manifest = generate(root, &api, &mut config);
    write(root, Path::new("crates/sample-core-ffi/tests/service.rs"), DRIVER);
    cargo(root, &manifest, &["test", "--quiet", "--test", "service"]);
}

/// Write the FFI crate with its service glue and return its manifest.
pub fn generate(root: &Path, api: &ApiSurface, config: &mut ResolvedCrateConfig) -> PathBuf {
    config
        .output_paths
        .insert("ffi".into(), root.join("crates/sample-core-ffi/src"));
    scaffold(root, api, config, Language::Ffi, "crates/sample-core-ffi");
    let mut files = FfiBackend.generate_bindings(api, config).expect("bindings");
    files.extend(FfiBackend.generate_service_api(api, config).expect("service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    standalone(root, "crates/sample-core-ffi")
}
