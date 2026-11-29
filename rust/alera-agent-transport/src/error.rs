use std::io;
use std::path::PathBuf;
use std::str::Utf8Error;
use std::time::Duration;

/// Errors returned by a JSON-lines transport.
#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    /// The process configuration cannot provide a usable bounded transport.
    #[error("invalid transport configuration: {reason}")]
    InvalidConfig { reason: &'static str },

    /// The child process could not be started.
    #[error("failed to spawn `{executable}`: {source}")]
    Spawn {
        executable: PathBuf,
        #[source]
        source: io::Error,
    },

    /// An I/O operation on the process pipes failed.
    #[error("transport {operation} failed: {source}")]
    Io {
        operation: &'static str,
        #[source]
        source: io::Error,
    },

    /// A serialized or received frame exceeded the configured limit.
    #[error("JSON frame is too large: {observed} bytes exceeds the {limit}-byte limit")]
    FrameTooLarge { limit: usize, observed: usize },

    /// The caller did not consume received messages quickly enough.
    #[error("received message queue is full at {capacity} messages")]
    OutputQueueFull { capacity: usize },

    /// A received frame was not valid UTF-8.
    #[error("received JSON frame is not valid UTF-8: {source}")]
    InvalidUtf8 {
        #[source]
        source: Utf8Error,
    },

    /// A received UTF-8 frame was not valid JSON.
    #[error("received invalid JSON: {source}")]
    InvalidJson {
        #[source]
        source: serde_json::Error,
    },

    /// A value could not be serialized for the outgoing protocol.
    #[error("could not serialize JSON frame: {source}")]
    Serialize {
        #[source]
        source: serde_json::Error,
    },

    /// The child closed the protocol unexpectedly or exited unsuccessfully.
    /// `stderr` is the bounded tail of its stderr with credentials masked.
    /// `signal` names the Unix signal that killed it, when one did.
    #[error(
        "provider process exited{}{}{}",
        format_exit_status(*code, *signal),
        format_stderr(stderr),
        exit_guidance(stderr)
    )]
    ProcessExited {
        code: Option<i32>,
        signal: Option<i32>,
        stderr: String,
    },

    /// The transport was used after it was closed.
    #[error("transport is closed")]
    Closed,

    /// The child did not stop within the configured shutdown timeout.
    #[error("provider process did not stop within {timeout:?}")]
    ShutdownTimeout { timeout: Duration },

    /// A write to the child did not complete within the configured timeout.
    #[error("transport {operation} timed out after {timeout:?}")]
    IoTimeout {
        operation: &'static str,
        timeout: Duration,
    },
}

fn format_exit_status(code: Option<i32>, signal: Option<i32>) -> String {
    match (code, signal) {
        (Some(code), _) => format!(" with exit code {code}"),
        (None, Some(signal)) => match signal_name(signal) {
            Some(name) => format!(" after signal {signal} ({name})"),
            None => format!(" after signal {signal}"),
        },
        (None, None) => String::new(),
    }
}

/// The name of a common POSIX signal; numbers match Linux and macOS.
pub(crate) fn signal_name(signal: i32) -> Option<&'static str> {
    Some(match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        _ => return None,
    })
}

/// What to do after an exit whose output shows a refused file access, as
/// macOS privacy protection does to a CLI in Desktop, Documents or
/// Downloads. Only the output is recognised; nothing more of it is quoted.
fn exit_guidance(stderr: &str) -> &'static str {
    let denied = stderr.contains("Operation not permitted")
        || stderr
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|word| word == "EPERM");
    if denied {
        ". It was denied access to a file or folder (EPERM). On macOS, allow Alera under \
         System Settings > Privacy & Security > Files and Folders, or move the project \
         out of Desktop, Documents or Downloads, then retry"
    } else {
        ""
    }
}

fn format_stderr(stderr: &str) -> String {
    if stderr.is_empty() {
        String::new()
    } else {
        format!("; stderr tail: {stderr:?}")
    }
}

impl TransportError {
    pub(crate) fn io(operation: &'static str, source: io::Error) -> Self {
        Self::Io { operation, source }
    }
}
