//! Whether a terminal shows a shell prompt, read from its processes.
//!
//! What agents report says when one is ready for input. This says that none is
//! there, so a message for an agent has no reader.

use super::Session;

impl Session {
    /// True only when the process in the foreground is known to be a shell that
    /// was not started to run a command. A session without a PTY, and Windows,
    /// where there is no foreground group to ask for, answer false.
    #[cfg(unix)]
    pub fn is_at_shell_prompt(&self) -> bool {
        self.running
            && self
                .master
                .as_ref()
                .and_then(|master| master.process_group_leader())
                .and_then(|leader| u32::try_from(leader).ok())
                .is_some_and(process_is_shell_at_prompt)
    }

    #[cfg(not(unix))]
    pub fn is_at_shell_prompt(&self) -> bool {
        false
    }
}

#[cfg(unix)]
fn process_is_shell_at_prompt(pid: u32) -> bool {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let pid = Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    system.process(pid).is_some_and(|process| {
        let arguments: Vec<String> = process
            .cmd()
            .iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        is_shell_at_prompt(&arguments)
    })
}

/// Reads a command line: a shell with neither a command nor a script to run.
/// `/bin/sh -c agent` and a `#!/bin/sh` wrapper around an agent are not.
#[cfg(any(unix, test))]
fn is_shell_at_prompt(arguments: &[String]) -> bool {
    let Some((program, options)) = arguments.split_first() else {
        return false;
    };
    let name = program.rsplit('/').next().unwrap_or(program);
    // A login shell is named with a leading dash.
    if !matches!(
        name.trim_start_matches('-'),
        "sh" | "bash" | "dash" | "zsh" | "ksh" | "mksh" | "ash" | "fish" | "tcsh" | "csh" | "nu"
    ) {
        return false;
    }
    let mut options = options.iter().map(String::as_str);
    while let Some(option) = options.next() {
        match option {
            // These take a value and the shell stays interactive.
            "--rcfile" | "--init-file" | "--init-command" | "--config" | "--env-config" | "-C"
            | "-o" | "+o" | "-O" | "+O" => {
                options.next();
            }
            "-" | "--" => return options.next().is_none(),
            "--command" | "--commands" => return false,
            long if long.starts_with("--") => {
                if long.starts_with("--command=") || long.starts_with("--commands=") {
                    return false;
                }
            }
            short if short.starts_with(['-', '+']) => {
                if short.contains('c') {
                    return false;
                }
            }
            _script => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::is_shell_at_prompt;

    fn at_prompt(command: &str) -> bool {
        let arguments: Vec<String> = command.split(' ').map(str::to_string).collect();
        is_shell_at_prompt(&arguments)
    }

    #[test]
    fn a_shell_with_nothing_to_run_is_at_its_prompt() {
        for command in [
            "/bin/sh",
            "-zsh",
            "/usr/bin/zsh -i -l",
            "bash --rcfile /tmp/rc -i",
            "bash --init-file=/tmp/rc",
            "bash -O extglob",
            "sh -s",
            "fish -C source",
            "fish --login --interactive",
        ] {
            assert!(at_prompt(command), "{command}");
        }
    }

    #[test]
    fn an_agent_or_a_shell_that_runs_one_is_not() {
        for command in [
            "claude",
            "node /usr/bin/codex",
            "/bin/sh -c claude",
            "/bin/sh -lc claude",
            "zsh -i -c codex",
            "fish --command=claude",
            "/bin/bash /usr/local/bin/claude --resume",
            "bash -- wrapper",
            "tmux attach",
            "ssh host",
        ] {
            assert!(!at_prompt(command), "{command}");
        }
        assert!(!is_shell_at_prompt(&[]));
    }
}
