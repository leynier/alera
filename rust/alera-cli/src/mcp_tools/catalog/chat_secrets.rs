//! `request_secret` (`agentChatSecretRequestsV1`): ask the person for a
//! secret, or up to 8 named values, in a private card. The agent never sees
//! a value; it gets owner-only file paths or a one-use `secretRef`. A value
//! the person already pasted in the chat is saved to a file with no card.

use serde_json::{json, Value};

use super::{execute, WAIT_TIMEOUT};
use crate::mcp_tools::schema::{object, one_of, string, text};
use crate::mcp_tools::{Invocation, ToolSpec};

fn fields() -> Value {
    json!({
        "type": "array",
        "minItems": 1,
        "maxItems": 8,
        "description": "Values only the person has, in one card, such as email + password. Saved as files; returns `files` by name.",
        "items": {
            "type": "object",
            "properties": {
                "name": {"type": "string", "description": "A letter, then up to 31 letters, digits or _."},
                "label": {"type": "string"},
                "placeholder": {"type": "string"},
                "secret": {"type": "boolean", "description": "false shows the typed value, such as an email."}
            },
            "required": ["name", "label"],
            "additionalProperties": false
        }
    })
}

pub(super) fn tools() -> Vec<ToolSpec> {
    let mut request = execute(
        "request_secret",
        "Request a Secret",
        "Ask the person for secrets in a private card, one value per single-line field; never combine values in one. Open it, don't offer it, and wait up to 45 seconds. You never see a value. Prefer delivery \"file\" (the default): you get an owner-only file path to read inside a shell command, e.g. TOKEN=\"$(cat <file>)\" wrangler whoami; never print it. delivery \"ref\" gives a one-use secretRef to spend with TOKEN=\"$(alera chat secret read --ref <ref>)\". `fields` asks several values in one card and returns `files` by name. Sign-in or setup page: `url`. A secret the person already pasted in this chat, for a child or a script: `value`, saved to a file with no card. Files and refs expire after 24 hours. On status pending, call again with the returned requestId to keep waiting; declined or cancelled carry a note on what to do. Only a person answers: never ask for a secret in chat or invent one, and a parent agent cannot answer for you.",
        || {
            object(
                &[
                    ("label", text("Card title, such as 'GitHub webhook secret'.", 200)),
                    ("reason", text("What it is for and where to get it. A link goes in `url`.", 2_000)),
                    ("placeholder", string("Hint shown in the empty field.")),
                    (
                        "delivery",
                        one_of(
                            "file (default, recommended) for a shell command; ref for alera chat secret read.",
                            &["file", "ref"],
                        ),
                    ),
                    ("fields", fields()),
                    ("url", string("Sign-in or setup page for the value, an http(s) URL. Shown as a button.")),
                    ("value", string("A secret the person pasted in this chat; saved to a file, no card.")),
                    (
                        "requestId",
                        string("The requestId a pending answer returned; keeps waiting on that card."),
                    ),
                ],
                &[],
            )
        },
        |arguments| {
            let invocation = Invocation::new("chat", &["request-secret"]);
            if let Some(request_id) = arguments.string("requestId") {
                return Ok(invocation.option("--secret-request-id", request_id));
            }
            let fields = arguments
                .array("fields")
                .map(|fields| Value::Array(fields.clone()).to_string());
            let invocation = invocation
                .option_if("--label", arguments.string("label"))
                .option_if("--reason", arguments.string("reason"))
                .option_if("--placeholder", arguments.string("placeholder"))
                .option_if("--delivery", arguments.string("delivery"))
                .option_if("--fields", fields)
                .option_if("--url", arguments.string("url"));
            // A pasted value travels on stdin, never on the command line.
            if let Some(value) = arguments.string("value").filter(|value| !value.is_empty()) {
                return Ok(invocation.flag("--value-stdin").stdin(value));
            }
            arguments.required("label")?;
            arguments.required("reason")?;
            Ok(invocation)
        },
    );
    request.timeout_seconds = WAIT_TIMEOUT;
    vec![request]
}
