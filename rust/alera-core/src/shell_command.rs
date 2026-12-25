//! How Alera runs a tool on a user's behalf (`gh`, `az`, `ollama`, setup
//! scripts). The desktop bridge and the sidecar's `host.process.run` both build
//! their commands here, so a tool invoked for a remote workspace runs exactly
//! as it would have locally.
//!
//! Arguments carry text from outside (a pull request title, a branch, a
//! prompt), so none of it may be read as shell syntax:
//!
//! - On unix the tool runs through `/bin/sh -c` with every token single-quoted.
//! - On Windows no shell line is built, because `cmd.exe` has no quoting that
//!   keeps every argument literal. The name is resolved here, which is what
//!   finds the `.cmd`/`.bat` shims that `ollama`, `claude` or `npm` install
//!   (`CreateProcess` only ever appends `.exe`), and the standard library quotes
//!   the arguments, applying its batch-file escaping, or refusing an argument it
//!   cannot pass safely, when the target is a `.cmd` or `.bat`.

#[cfg(any(feature = "async-process", windows, test))]
use std::collections::HashMap;
#[cfg(any(windows, test))]
use std::path::{Path, PathBuf};

/// The `/bin/sh -c` line for a tool.
#[cfg(any(all(feature = "async-process", not(windows)), test))]
fn posix_shell_line(executable: &str, arguments: &[String]) -> String {
    let mut line = single_quoted(executable);
    for argument in arguments {
        line.push(' ');
        line.push_str(&single_quoted(argument));
    }
    line
}

/// `'` cannot be escaped inside single quotes, so it is spliced in as a
/// double-quoted fragment: `'` + `"'"` + `'`.
#[cfg(any(all(feature = "async-process", not(windows)), test))]
fn single_quoted(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

/// What `cmd.exe` does for a tool that is not installed, which callers tell
/// apart from a tool that failed. Constant, so it carries no outside text.
#[cfg(any(windows, test))]
const WINDOWS_MISSING_TOOL_LINE: &str = "/d /s /c \"echo The tool is not recognized as an internal or external command. 1>&2& exit /b 9009\"";

/// The async command for `executable arguments...`: windowless, in its own
/// process group on unix (the shell does not necessarily exec the tool, so
/// killing the shell alone can leave the real process holding the output
/// pipes), with the parent environment kept unless `include_parent_environment`
/// is false.
#[cfg(feature = "async-process")]
pub fn shell_command(
    executable: &str,
    arguments: &[String],
    working_directory: Option<&str>,
    environment: Option<&HashMap<String, String>>,
    include_parent_environment: bool,
) -> tokio::process::Command {
    #[cfg(not(windows))]
    let mut command = {
        let mut command = crate::child_process::windowless_async_command("/bin/sh");
        command.args(["-c", &posix_shell_line(executable, arguments)]);
        command.process_group(0);
        command
    };
    #[cfg(windows)]
    let mut command = match resolve_windows_program(
        executable,
        working_directory,
        windows_variable(environment, "PATH").as_deref(),
        windows_variable(environment, "PATHEXT").as_deref(),
        |candidate| candidate.is_file(),
    ) {
        Some(program) => {
            let mut command = crate::child_process::windowless_async_command(program);
            command.args(arguments);
            command
        }
        None => {
            let mut command = crate::child_process::windowless_async_command("cmd.exe");
            command.raw_arg(WINDOWS_MISSING_TOOL_LINE);
            command
        }
    };
    if let Some(working_directory) = working_directory {
        command.current_dir(working_directory);
    }
    if !include_parent_environment {
        command.env_clear();
    }
    if let Some(environment) = environment {
        command.envs(environment);
    }
    command.kill_on_drop(true);
    command
}

#[cfg(windows)]
fn windows_variable(environment: Option<&HashMap<String, String>>, name: &str) -> Option<String> {
    environment
        .and_then(|values| {
            values
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        })
        .or_else(|| std::env::var(name).ok())
}

/// The file a tool name stands for. A bare name is looked up in `path` with the
/// `path_extensions`; the working directory is never searched, so a repository
/// cannot plant its own `gh.cmd`. A name with a directory is taken as a path
/// from the working directory, with the same extensions.
#[cfg(any(windows, test))]
fn resolve_windows_program(
    executable: &str,
    working_directory: Option<&str>,
    path: Option<&str>,
    path_extensions: Option<&str>,
    is_file: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let directories: Vec<PathBuf> = if executable.contains(['/', '\\']) {
        vec![working_directory.map(PathBuf::from).unwrap_or_default()]
    } else {
        path.unwrap_or_default()
            .split(';')
            .map(|directory| directory.trim().trim_matches('"'))
            .filter(|directory| !directory.is_empty())
            .map(PathBuf::from)
            .collect()
    };
    let as_named = Path::new(executable).extension().map(|_| "");
    let extensions: Vec<&str> = as_named
        .into_iter()
        .chain(
            path_extensions
                .unwrap_or(".COM;.EXE;.BAT;.CMD")
                .split(';')
                .filter(|extension| !extension.is_empty()),
        )
        .collect();
    directories
        .iter()
        .flat_map(|directory| {
            extensions
                .iter()
                .map(move |extension| directory.join(format!("{executable}{extension}")))
        })
        .find(|candidate| is_file(candidate))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn posix_line_single_quotes_every_token() {
        assert_eq!(
            posix_shell_line("gh", &args(&["pr", "list", "--json", "number"])),
            "'gh' 'pr' 'list' '--json' 'number'"
        );
        assert_eq!(
            posix_shell_line("echo", &args(&["it's fine"])),
            "'echo' 'it'\"'\"'s fine'"
        );
    }

    #[test]
    fn windows_names_resolve_to_shims_on_path_and_never_to_the_checkout() {
        let shim = Path::new("bin").join("gh.CMD");
        let planted = Path::new("repo").join("gh.CMD");
        let present = |candidate: &Path| candidate == shim || candidate == planted;
        let resolve = |path| {
            resolve_windows_program("gh", Some("repo"), Some(path), Some(".EXE;.CMD"), present)
        };
        assert_eq!(resolve("other;\"bin\""), Some(shim.clone()));
        assert_eq!(resolve("other"), None, "a missing tool stays missing");
    }

    #[test]
    fn windows_names_with_an_extension_or_a_directory_are_used_as_given() {
        let exact = Path::new("bin").join("glab.exe");
        assert_eq!(
            resolve_windows_program("glab.exe", None, Some("bin"), None, |path| path == exact),
            Some(exact)
        );
        let versioned = Path::new("bin").join("python3.12.EXE");
        assert_eq!(
            resolve_windows_program("python3.12", None, Some("bin"), None, |path| path
                == versioned),
            Some(versioned)
        );
        let script = Path::new("repo").join("tools/setup.CMD");
        assert_eq!(
            resolve_windows_program("tools/setup", Some("repo"), Some("bin"), None, |path| path
                == script),
            Some(script)
        );
    }

    #[test]
    fn a_missing_windows_tool_reads_like_the_shells_own_answer() {
        assert!(WINDOWS_MISSING_TOOL_LINE.contains("is not recognized as an internal"));
        assert!(WINDOWS_MISSING_TOOL_LINE.ends_with("exit /b 9009\""));
    }

    #[cfg(all(windows, feature = "async-process"))]
    mod windows {
        use super::*;

        const OUTSIDE_TEXT: &[&str] = &[
            r#"a" & echo injected> planted.txt & ""#,
            "50% of %PATH%",
            "plain | more > planted.txt",
            r#"he said "hi""#,
            "^caret^ (group)",
        ];

        async fn run(
            directory: &Path,
            executable: &str,
            arguments: &[String],
        ) -> crate::captured_process::CapturedProcessOutput {
            let command = shell_command(
                executable,
                arguments,
                Some(directory.to_str().unwrap()),
                None,
                true,
            );
            crate::captured_process::run_command(command, executable, None, 65536, None)
                .await
                .unwrap()
        }

        #[tokio::test]
        async fn arguments_reach_a_program_literally() {
            let directory = tempfile::tempdir().unwrap();
            std::fs::write(
                directory.path().join("print.ps1"),
                "[Console]::Out.Write(($args -join \"`n\"))",
            )
            .unwrap();
            let mut arguments = args(&["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
            arguments.push("print.ps1".into());
            arguments.extend(args(OUTSIDE_TEXT));
            let output = run(directory.path(), "powershell", &arguments).await;
            assert_eq!(output.stdout, OUTSIDE_TEXT.join("\n"), "{}", output.stderr);
            assert!(!directory.path().join("planted.txt").exists());
        }

        #[tokio::test]
        async fn arguments_never_run_as_commands_in_a_batch_shim() {
            let directory = tempfile::tempdir().unwrap();
            std::fs::write(
                directory.path().join("shim.cmd"),
                "@echo off\r\n> ran.txt echo ran\r\n",
            )
            .unwrap();
            for text in OUTSIDE_TEXT {
                let output = run(directory.path(), "./shim", &args(&[text])).await;
                assert_eq!(output.exit_code, 0, "{text}: {}", output.stderr);
                assert!(directory.path().join("ran.txt").exists());
                assert!(!directory.path().join("planted.txt").exists(), "{text}");
            }
        }

        #[tokio::test]
        async fn a_missing_tool_exits_like_the_shell() {
            let directory = tempfile::tempdir().unwrap();
            let output = run(directory.path(), "alera-no-such-tool", &[]).await;
            assert_eq!(output.exit_code, 9009);
            assert!(
                output.stderr.contains("is not recognized"),
                "{}",
                output.stderr
            );
        }
    }
}
