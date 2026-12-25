//! Detects Cargo test binaries, and marks the processes they start.
//!
//! `cfg(test)` only covers the crate under test, and a Cargo feature would make
//! `cargo test` and `cargo build` compile this crate twice. Debug builds carry
//! this code instead; release builds do not contain it.

use std::path::Path;
use std::sync::LazyLock;

/// Set on every process that a test binary starts, and inherited from there.
const STARTED_BY_TEST: &str = "ALERA_STARTED_BY_CARGO_TEST";

static IS_TEST_BINARY: LazyLock<bool> =
    LazyLock::new(|| std::env::current_exe().is_ok_and(|path| is_test_binary(&path)));

/// Cargo runs test binaries from `deps` and leaves the final ones above it.
fn is_test_binary(executable: &Path) -> bool {
    executable
        .parent()
        .and_then(Path::file_name)
        .is_some_and(|directory| directory == "deps")
}

/// Whether this process is a Cargo test binary.
pub fn is_current_process() -> bool {
    *IS_TEST_BINARY
}

/// Whether a Cargo test binary is this process or started it, directly or not.
pub fn owns_current_process() -> bool {
    is_current_process() || std::env::var_os(STARTED_BY_TEST).is_some()
}

/// The variable a test binary has to pass to the processes it starts. Commands
/// built by [`crate::child_process`] already carry it.
pub fn child_marker() -> Option<(&'static str, &'static str)> {
    is_current_process().then_some((STARTED_BY_TEST, "1"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_cargo_test_binaries_are_detected() {
        assert!(is_current_process());
        assert!(owns_current_process());
        assert!(is_test_binary(Path::new("target/debug/deps/alera-0a1b2c")));
        assert!(!is_test_binary(Path::new("target/debug/alera")));
        assert!(!is_test_binary(Path::new(
            "/opt/alera/resources/alera/alera"
        )));
    }

    #[test]
    fn commands_built_in_a_test_carry_the_marker() {
        let command = crate::child_process::windowless_command("alera");
        assert!(command
            .get_envs()
            .any(|(name, value)| name == STARTED_BY_TEST && value.is_some()));
    }
}
