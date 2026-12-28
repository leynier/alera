//! A client that starts a host beside one that is still starting or exiting.
//! Both look the same from outside: a live owner without a control file. The
//! real host stands in for both, with its control file moved away.

use super::*;

/// Stops whichever host owns the directory and waits for its exit.
struct RuntimeCleanup<'a>(&'a Path);

impl Drop for RuntimeCleanup<'_> {
    fn drop(&mut self) {
        let _ = runtime_cli(self.0, &["clear", "--force"]).output();
    }
}

fn runtime_cli(runtime_dir: &Path, args: &[&str]) -> Command {
    let mut command = windowless_command(env!("CARGO_BIN_EXE_alera"));
    command
        .args(["runtime", "--runtime-dir"])
        .arg(runtime_dir)
        .arg("--json")
        .args(args);
    command
}

fn owner_pid(runtime_dir: &Path) -> u64 {
    let record: Value =
        serde_json::from_slice(&std::fs::read(runtime_dir.join("runtime-owner.json")).unwrap())
            .unwrap();
    record["pid"].as_u64().unwrap()
}

/// Starts a client beside the hidden host and gives it time to answer too
/// early. One that refuses at once has already exited when this returns.
fn start_beside_hidden_host(runtime_dir: &Path) -> Child {
    let mut client = runtime_cli(runtime_dir, &["start"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(1);
    while client.try_wait().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(25));
    }
    client
}

fn assert_started(client: Child) {
    let output = client.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_client_connects_to_an_owner_that_publishes_its_control_file_late() {
    let dir = tempfile::tempdir().unwrap();
    let runtime_dir = dir.path().join("runtime");
    let control_path = runtime_dir.join("runtime-host.json");
    let hidden_path = runtime_dir.join("hidden.json");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    let _cleanup = RuntimeCleanup(&runtime_dir);
    let mut owner = HostGuard::new(spawn_host(&runtime_dir, &control_path, "owner-token"));
    let pid = owner.child_mut().id();
    read_control_for_pid(&control_path, pid);
    std::fs::rename(&control_path, &hidden_path).unwrap();

    let client = start_beside_hidden_host(&runtime_dir);
    std::fs::rename(&hidden_path, &control_path).unwrap();

    assert_started(client);
    assert_eq!(owner_pid(&runtime_dir), u64::from(pid));
    assert!(owner.child_mut().try_wait().unwrap().is_none());
}

#[test]
fn a_client_starts_a_new_host_once_the_previous_owner_exits_late() {
    let dir = tempfile::tempdir().unwrap();
    let runtime_dir = dir.path().join("runtime");
    let control_path = runtime_dir.join("runtime-host.json");
    std::fs::create_dir_all(&runtime_dir).unwrap();
    let _cleanup = RuntimeCleanup(&runtime_dir);
    let mut owner = HostGuard::new(spawn_host(&runtime_dir, &control_path, "owner-token"));
    let pid = owner.child_mut().id();
    read_control_for_pid(&control_path, pid);
    std::fs::remove_file(&control_path).unwrap();

    let client = start_beside_hidden_host(&runtime_dir);
    owner.stop();

    assert_started(client);
    assert_ne!(owner_pid(&runtime_dir), u64::from(pid));
}
