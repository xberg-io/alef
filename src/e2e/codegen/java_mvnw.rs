//! Maven wrapper scripts (mvnw + mvnw.cmd + maven-wrapper.properties) for Java e2e test_app.
//!
//! The scripts are the upstream `only-script` wrapper distribution, unmodified, under `assets/maven-wrapper/`.
//! The `.mvn/wrapper/maven-wrapper.jar` is not included — the wrapper scripts
//! download Maven on first invocation from the URL in maven-wrapper.properties.

/// Unix shell wrapper script (mvnw).
/// Version: 3.4.0
pub const MVNW_UNIX: &str = include_str!("../../../assets/maven-wrapper/mvnw");

/// Windows batch wrapper script (mvnw.cmd).
/// Version: 3.4.0
pub const MVNW_WINDOWS: &str = include_str!("../../../assets/maven-wrapper/mvnw.cmd");

/// Maven wrapper properties file (.mvn/wrapper/maven-wrapper.properties).
/// Specifies Maven 3.10.3 distribution URL.
pub const MAVEN_WRAPPER_PROPERTIES: &str = r#"wrapperVersion=3.4.0
distributionType=only-script
distributionUrl=https://repo.maven.apache.org/maven2/org/apache/maven/apache-maven/3.10.3/apache-maven-3.10.3-bin.zip
"#;
