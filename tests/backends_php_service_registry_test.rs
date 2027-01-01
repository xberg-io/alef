//! The PHP service bridge names its callable in a thread-local registry. Compile the emitted registry
//! against stand-ins for ext-php-rs and check that a handler is only ever found where, and as long as,
//! it was registered.

use std::process::Command;

const STUBS: &str = r#"
#![allow(dead_code, unused_imports)]

mod ext_php_rs {
    pub mod builders {
        pub struct ModuleBuilder;
    }
    pub mod convert {
        pub trait FromZval {}
    }
    pub mod error {
        #[derive(Debug)]
        pub struct Error;
        impl std::fmt::Display for Error {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("call failed")
            }
        }
    }
    pub mod prelude {
        #[derive(Debug)]
        pub struct PhpException(pub String);
        impl PhpException {
            pub fn from_message(message: String) -> Self {
                Self(message)
            }
        }
        pub type PhpResult<T> = Result<T, PhpException>;
    }
    pub mod types {
        /// A value, or the callable of that name.
        pub struct Zval(pub String);
        impl Zval {
            pub fn is_callable(&self) -> bool {
                true
            }
            pub fn shallow_clone(&self) -> Zval {
                Zval(self.0.clone())
            }
            pub fn string(&self) -> Option<String> {
                Some(self.0.clone())
            }
        }
        pub trait Argument {
            fn text(&self) -> String;
        }
        impl Argument for &str {
            fn text(&self) -> String {
                (*self).to_owned()
            }
        }
        impl Argument for bool {
            fn text(&self) -> String {
                self.to_string()
            }
        }
        impl Argument for Zval {
            fn text(&self) -> String {
                self.0.clone()
            }
        }
        /// `json_encode` returns its argument; every other callable returns its own name.
        pub struct ZendCallable(String);
        impl ZendCallable {
            pub fn new(value: &Zval) -> Result<Self, super::error::Error> {
                Ok(Self(value.0.clone()))
            }
            pub fn try_from_name(name: &str) -> Result<Self, super::error::Error> {
                Ok(Self(name.to_owned()))
            }
            pub fn try_call(&self, arguments: Vec<&dyn Argument>) -> Result<Zval, super::error::Error> {
                Ok(Zval(if self.0 == "json_encode" {
                    arguments[0].text()
                } else {
                    self.0.clone()
                }))
            }
        }
        pub struct ZendClassObject;
    }
    pub mod zend {
        pub struct Exception;
        impl Exception {
            pub fn try_call_method(
                &self,
                _name: &str,
                _arguments: Vec<&dyn super::types::Argument>,
            ) -> Result<super::types::Zval, super::error::Error> {
                Err(super::error::Error)
            }
        }
        pub struct ExecutorGlobals;
        impl ExecutorGlobals {
            pub fn take_exception() -> Option<Exception> {
                None
            }
        }
    }
}
"#;

const DRIVER: &str = r#"
fn main() {
    let first = Zval("first".to_owned());
    let scope = PhpHandlerScope::new();
    let handler = register_php_handler(&first).expect("registers");
    assert_eq!(call_php_handler(handler, "{}").as_deref(), Ok("first"));

    // Another PHP thread has registered a handler of its own.
    let elsewhere = std::thread::spawn(move || {
        let _scope = PhpHandlerScope::new();
        register_php_handler(&Zval("second".to_owned())).expect("registers");
        call_php_handler(handler, "{}")
    })
    .join()
    .expect("join");
    assert!(elsewhere.is_err(), "another thread's handler answered: {elsewhere:?}");

    // A bridge kept past its service call must not reach the handler of a later one.
    drop(scope);
    let _scope = PhpHandlerScope::new();
    register_php_handler(&Zval("third".to_owned())).expect("registers");
    let stale = call_php_handler(handler, "{}");
    assert!(stale.is_err(), "a later call's handler answered: {stale:?}");
}
"#;

#[test]
fn a_php_handler_is_found_only_by_the_thread_and_call_that_registered_it() {
    let header = include_str!("../src/backends/php/templates/php_service_rust_header.jinja");
    let header = header
        .lines()
        .filter(|line| !line.starts_with("#!["))
        .collect::<Vec<_>>()
        .join("\n");
    let directory = tempfile::tempdir().expect("tempdir");
    let source = directory.path().join("registry.rs");
    let binary = directory
        .path()
        .join(format!("registry{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&source, format!("{STUBS}\n{header}\n{DRIVER}")).expect("source");
    let compiled = Command::new("rustc")
        .arg("--edition=2024")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("rustc");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let run = Command::new(&binary).output().expect("runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}
