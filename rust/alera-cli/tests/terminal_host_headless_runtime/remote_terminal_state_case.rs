use super::super::host_link_mirror_case::hub_and_satellite_with_kind;
use super::super::*;

const SHELL: &str = "desktop-shell";
const PROXIED: &str = "proxied-agent";

struct Host {
    writer: TcpStream,
    reader: BufReader<TcpStream>,
    next_id: i64,
}

impl Host {
    fn connect(port: u16, token: &str) -> Self {
        let (writer, reader) = connect(port, token);
        Self {
            writer,
            reader,
            next_id: 0,
        }
    }

    fn ask(&mut self, request_type: &str, payload: Value) -> Value {
        self.next_id += 1;
        send(
            &mut self.writer,
            json!({"id": self.next_id, "type": request_type, "payload": payload}),
        );
        read_response(&mut self.reader, self.next_id)
    }

    fn ok(&mut self, request_type: &str, payload: Value) -> Value {
        let answer = self.ask(request_type, payload);
        assert_eq!(answer["ok"], true, "{request_type}: {answer}");
        answer["payload"].clone()
    }

    fn terminal(&mut self, id: &str, workspace_id: &str, shell: &str) {
        self.ok(
            "createOrAttach",
            json!({
                "sessionId": id, "workspaceId": workspace_id, "tabId": format!("{id}-tab"),
                "workingDirectory": "/tmp", "cols": 80, "rows": 24,
                "launch": {"shell": shell, "arguments": [],
                    "environment": {"PATH": "/usr/bin:/bin", "TERM": "xterm"}},
            }),
        );
    }

    fn agent_state(&mut self, handle: &str) -> Value {
        self.ok("orchestration.terminals", json!({}))["terminals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|terminal| terminal["handle"] == handle)
            .unwrap()["agentState"]
            .clone()
    }
}

fn status(handle: &str, state: &str) -> Value {
    json!({"entries": [{"terminalSessionId": handle, "agentType": "claude", "state": state}]})
}

/// Longer than the delayed Enter that submits a delivered message.
const DELIVERY: Duration = Duration::from_millis(1500);

/// A desktop runtime and a remote runtime, joined by a real host link.
#[test]
fn a_remote_host_reports_the_state_of_its_own_terminals_only() {
    let fixture = hub_and_satellite_with_kind("folder");
    let mut desktop = Host::connect(fixture.hub_port, "hub-token");
    let mut server = Host::connect(fixture.satellite_port, "satellite-token");
    let ran = fixture.hub.join("submitted");
    desktop.ok(
        "workspace.upsert",
        workspace_payload("desk", &fixture.hub.parent().unwrap().join("local-project")),
    );
    desktop.ok(
        "runtimeSettings.update",
        json!({"agentStatusHooks": {"claude": true}}),
    );
    desktop.ok("hostLink.mirrorWorkspace", json!({"workspaceId": "task"}));
    desktop.terminal(SHELL, "desk", "/bin/sh");
    desktop.terminal(PROXIED, "task", "/bin/cat");
    let mut forward = |request_type: &str, payload: Value| {
        server.ok(
            "hub.forward",
            json!({"type": request_type, "payload": payload}),
        )
    };
    let message = json!({
        "from": PROXIED, "to": SHELL, "subject": "hello",
        "body": format!("touch '{}'", ran.display()),
    });

    forward("orchestration.agentStatus", status(SHELL, "done"));
    forward("orchestration.agentStatus", status(PROXIED, "done"));
    assert_eq!(desktop.agent_state(SHELL), Value::Null);
    assert_eq!(desktop.agent_state(PROXIED), "done", "its own terminal");
    let sent = forward("orchestration.send", message.clone());
    assert_eq!(sent["deliveryMode"], "unavailable", "{sent}");
    std::thread::sleep(DELIVERY);
    assert!(!ran.exists());

    // Its own agent still gets its messages.
    let own = forward(
        "orchestration.send",
        json!({"from": "coord", "to": PROXIED, "subject": "next"}),
    );
    assert_eq!(own["deliveryMode"], "pasted_now", "{own}");

    // The hooks a remote host relays follow the same rule.
    server.terminal(SHELL, "desk", "/bin/cat");
    server.terminal(PROXIED, "task", "/bin/cat");
    for (handle, workspace_id) in [(SHELL, "desk"), (PROXIED, "task")] {
        post_hook_for_terminal(
            &fixture.satellite,
            "claude",
            "UserPromptSubmit",
            handle,
            workspace_id,
            &format!("{handle}-tab"),
        );
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while desktop.agent_state(PROXIED) != "working" {
        assert!(Instant::now() < deadline, "the relayed hook never arrived");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(desktop.agent_state(SHELL), Value::Null);

    // What the desktop reported about its own agent stays.
    desktop.ok("orchestration.agentStatus", status(SHELL, "working"));
    server.ok(
        "hub.forward",
        json!({"type": "orchestration.agentStatus",
            "payload": {"entries": [{"terminalSessionId": SHELL, "removed": true}]}}),
    );
    assert_eq!(desktop.agent_state(SHELL), "working");
}

/// Whatever was reported, a message is not submitted to a shell prompt.
#[test]
fn a_message_is_never_submitted_at_a_shell_prompt() {
    let directory = tempfile::tempdir().unwrap();
    let (_guard, port) = spawn_host(directory.path(), "desk-token");
    let mut desktop = Host::connect(port, "desk-token");
    let ran = directory.path().join("submitted");
    desktop.terminal(SHELL, "desk", "/bin/sh");
    desktop.ok("orchestration.agentStatus", status(SHELL, "done"));
    let sent = desktop.ok(
        "orchestration.send",
        json!({"from": "coord", "to": SHELL, "subject": "hello",
            "body": format!("touch '{}'", ran.display())}),
    );
    std::thread::sleep(DELIVERY);
    assert!(!ran.exists());
    assert_eq!(sent["deliveryMode"], "unavailable", "{sent}");
}
