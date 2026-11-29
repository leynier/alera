use super::*;
use alera_provider_protocol::NativeTask;

impl ClaudeProvider {
    pub(super) fn map_native_task(&mut self, subtype: &str, payload: &Value) -> Vec<ProviderEvent> {
        let raw = self.raw(subtype, payload.clone());
        let Some(task_id) = canonical_payload::task_id(payload).filter(|id| !id.trim().is_empty())
        else {
            return vec![self.event(
                EventKind::RuntimeWarning,
                json!({"message":"Claude task message has no native task id","detail":payload}),
                raw,
            )];
        };
        let native_status =
            canonical_payload::text_field(payload.get("patch").unwrap_or(payload), &["status"])
                .or_else(|| canonical_payload::text_field(payload, &["status"]));
        let status = canonical_payload::task_status(payload.get("patch").unwrap_or(payload))
            .map(str::to_owned)
            .or(native_status.clone());
        let terminal = matches!(
            status.as_deref(),
            Some("completed" | "failed" | "stopped" | "cancelled" | "interrupted")
        );
        let kind = if subtype == "task_notification"
            || terminal
            || subtype.contains("complete")
            || subtype.contains("finish")
        {
            EventKind::TaskCompleted
        } else if subtype.contains("start") {
            EventKind::TaskStarted
        } else if subtype.contains("progress") || subtype.contains("output") {
            EventKind::TaskProgress
        } else {
            EventKind::TaskUpdated
        };
        let task = NativeTask {
            native_task_id: Some(task_id.clone()),
            parent_native_thread_id: canonical_payload::text_field(
                payload,
                &["session_id", "sessionId"],
            ),
            child_native_thread_ids: Vec::new(),
            native_tool_call_id: canonical_payload::text_field(
                payload,
                &["tool_use_id", "toolUseId"],
            ),
            status: native_status,
        };
        let display_status = if kind == EventKind::TaskCompleted
            && matches!(status.as_deref(), Some("cancelled" | "interrupted"))
        {
            Some("stopped".to_owned())
        } else {
            status
        };
        let task_type = canonical_payload::text_field(payload, &["task_type", "taskType"]);
        // Claude runs background Bash as a local_bash task the agent need not
        // wait on. Every other task is a sub-agent whose result returns to it.
        let background_command = task_type.as_deref() == Some("local_bash");
        let awaited = (kind == EventKind::TaskStarted && !background_command).then_some(true);
        self.background_tasks.observe(
            &kind,
            &task_id,
            background_command && payload.get("is_backgrounded") != Some(&Value::Bool(false)),
        );
        if !background_command {
            self.background_tasks.observe_subagent(&kind, &task_id);
        }
        let mut normalized = canonical_payload::compact_nulls(json!({
            "taskId":task_id,
            "awaited":awaited,
            // Undeclared SDK field: the sub-agent whose own background work this is.
            "parentTaskId":canonical_payload::text_field(payload, &["parent_task_id", "parentTaskId"]),
            "description":canonical_payload::text_field(payload, &["description", "title", "command"]),
            "summary":canonical_payload::text_field(payload, &["summary", "output", "message"])
                .map(|summary| super::subagent_result::clean_subagent_result(&summary).unwrap_or(summary)),
            "taskType":task_type,
            "status":display_status,
            "nativeTask":task,
            "detail":payload,
        }));
        if let Some(workflow) = self.workflow_frame(&task_id, payload) {
            normalized["workflow"] = workflow;
        }
        if kind == EventKind::TaskCompleted && normalized.get("status").is_none() {
            normalized["status"] = json!(canonical_payload::completed_task_status(payload));
        }
        let backgrounded = payload
            .get("patch")
            .and_then(|patch| patch.get("is_backgrounded"))
            == Some(&Value::Bool(true));
        let mut events = Vec::new();
        if kind == EventKind::TaskStarted {
            self.start_command_output(&task_id, payload);
        } else if kind == EventKind::TaskCompleted || backgrounded {
            events.extend(self.stop_task_output(&task_id));
        }
        events.push(self.event(kind, normalized, raw));
        events
    }
}
