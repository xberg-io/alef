//! Gradle wrapper scripts and properties for Kotlin/Android AAR projects.
//!
//! The Gradle wrapper allows a project to build with a specific Gradle version
//! without requiring a pre-installed Gradle distribution. This module provides
//! the necessary files: gradle/wrapper/gradle-wrapper.properties, gradlew, gradlew.bat,
//! and gradle/wrapper/gradle-wrapper.jar (base64-encoded).

/// Return the gradle-wrapper.jar content as base64-encoded string.
/// This is the official Gradle wrapper JAR of the release named by `GRADLE_VERSION`, generated with
/// `gradle wrapper` and stored as base64 so it can be embedded as a string and decoded at write time.
pub(super) fn get_gradle_wrapper_jar_base64() -> String {
    include_str!("../../../assets/gradle-wrapper/gradle-wrapper.jar.b64")
        .chars()
        .filter(|ch| !ch.is_ascii_whitespace())
        .collect()
}

/// Render `gradle/wrapper/gradle-wrapper.properties` for the gradle wrapper.
///
/// Points to a Gradle distribution URL. This file is downloaded/cached by the
/// wrapper scripts on first invocation. Uses the central GRADLE_VERSION constant
/// defined in template_versions::toolchain.
pub(super) fn render_gradle_wrapper_properties() -> String {
    let gradle_version = crate::core::template_versions::toolchain::GRADLE_VERSION;
    format!(
        r#"distributionBase=GRADLE_USER_HOME
distributionPath=wrapper/dists
distributionUrl=https\://services.gradle.org/distributions/gradle-{gradle_version}-bin.zip
networkTimeout=10000
validateDistributionUrl=true
zipStoreBase=GRADLE_USER_HOME
zipStorePath=wrapper/dists
"#
    )
}

/// Unix shell script for gradle wrapper (`gradlew`).
///
/// Launches `gradle-wrapper.jar`, which downloads the distribution named in
/// gradle-wrapper.properties. Shebang triggers 0755
/// chmod in the file writer.
pub(super) const GRADLE_WRAPPER_UNIX: &str = include_str!("../../../assets/gradle-wrapper/gradlew");

/// Windows batch script for gradle wrapper (`gradlew.bat`).
pub(super) const GRADLE_WRAPPER_WINDOWS: &str = include_str!("../../../assets/gradle-wrapper/gradlew.bat");

#[cfg(test)]
mod tests {
    use super::*;

    /// Gradle wrapper properties must reference a valid Gradle version and
    /// point to services.gradle.org distribution URL.
    #[test]
    fn gradle_wrapper_properties_includes_valid_distribution_url() {
        let output = render_gradle_wrapper_properties();
        assert!(
            output.contains("services.gradle.org/distributions/gradle-"),
            "gradle-wrapper.properties must reference services.gradle.org distribution, got:\n{output}"
        );
        assert!(
            output.contains("-bin.zip"),
            "gradle-wrapper.properties must reference -bin.zip distribution, got:\n{output}"
        );
        assert!(
            output.contains("distributionBase=GRADLE_USER_HOME"),
            "gradle-wrapper.properties must set distributionBase, got:\n{output}"
        );
    }

    /// The gradle wrapper unix script must contain shebang and valid shell syntax.
    #[test]
    fn gradle_wrapper_unix_script_is_valid_shell() {
        assert!(
            GRADLE_WRAPPER_UNIX.starts_with("#!/bin/sh"),
            "gradlew must start with #!/bin/sh shebang"
        );
        assert!(
            GRADLE_WRAPPER_UNIX.contains("-jar \"$APP_HOME/gradle/wrapper/gradle-wrapper.jar\""),
            "gradlew must launch the wrapper JAR"
        );
    }

    /// The gradle wrapper windows script must be valid batch syntax.
    #[test]
    fn gradle_wrapper_windows_script_is_valid_batch() {
        assert!(
            GRADLE_WRAPPER_WINDOWS.starts_with("@rem"),
            "gradlew.bat must start with @rem comment"
        );
        assert!(
            GRADLE_WRAPPER_WINDOWS.contains("java.exe"),
            "gradlew.bat must reference java.exe"
        );
        assert!(
            GRADLE_WRAPPER_WINDOWS.contains(r#"-jar "%APP_HOME%\gradle\wrapper\gradle-wrapper.jar""#),
            "gradlew.bat must launch the wrapper JAR"
        );
    }

    /// gradle-wrapper.jar must be emitted as base64-encoded content.
    /// The file writer will detect the .jar extension and decode it automatically.
    #[test]
    fn gradle_wrapper_jar_is_base64_encoded() {
        let jar_b64 = get_gradle_wrapper_jar_base64();
        assert!(
            jar_b64.starts_with("UEsD"),
            "gradle-wrapper.jar base64 must start with encoded ZIP magic bytes 'UEsD', got:\n{}",
            &jar_b64[..std::cmp::min(50, jar_b64.len())]
        );
        assert!(
            !jar_b64.contains('\n'),
            "gradle-wrapper.jar base64 must not contain newlines"
        );
    }
}
