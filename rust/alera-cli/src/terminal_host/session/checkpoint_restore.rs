use super::*;

impl Session {
    /// Rebuild a non-running session from a persisted checkpoint, or `None` if
    /// there is no usable checkpoint.
    pub async fn restore_exited(
        session_id: String,
        workspace_id: String,
        tab_id: String,
        store: &TerminalHostHistoryStore,
        max_bytes: usize,
    ) -> Option<Session> {
        let checkpoint = match store.read(&session_id, max_bytes).await {
            Ok(Some(checkpoint)) => checkpoint,
            _ => return None,
        };
        let (exit_code, ended_at) = if checkpoint.ended_at.is_none() {
            (Some(-1), None)
        } else {
            (Some(checkpoint.exit_code.unwrap_or(0)), checkpoint.ended_at)
        };
        let mut title_tracker = TerminalTitleTracker::default();
        title_tracker.feed(&checkpoint.buffer);
        Some(Session {
            #[cfg(unix)]
            child_reaper: Arc::default(),
            instance_id: next_session_instance_id(),
            initial_agent_prompt_delivered: false,
            id: session_id,
            workspace_id,
            tab_id,
            working_directory: checkpoint.working_directory,
            provider_setup: None,
            provider_setup_desktop_leases: Default::default(),
            clients: HashSet::new(),
            observer_clients: HashSet::new(),
            driver: SessionDriver::Idle,
            desktop_dims: None,
            current_dims: (80, 24),
            output_paused_clients: HashSet::new(),
            output_resync_pending_clients: HashSet::new(),
            delivered_output_cursors: HashMap::new(),
            buffer: ScrollbackBuffer::new(max_bytes, &checkpoint.buffer),
            running: false,
            exit_code,
            ended_at,
            shell: None,
            master: None,
            input_tx: None,
            killer: None,
            #[cfg(windows)]
            process_job: None,
            terminated: false,
            termination_requested: false,
            history_barrier_held: false,
            checkpoint_gen: 0,
            checkpoint_armed: false,
            checkpoint_retry_timer: None,
            output_batch: Vec::new(),
            output_batch_gen: 0,
            output_batch_armed: false,
            durable_output_batch: Vec::new(),
            durable_output_batch_gen: 0,
            durable_output_batch_armed: false,
            durable_retry_timer: None,
            durable_output_batch_sequence: 0,
            durable_output_failures: VecDeque::new(),
            pending_pty_ack: None,
            deferred_exit: None,
            checkpoint_job: None,
            checkpoint_output_blocked: false,
            checkpoint_waits_for_history: false,
            output_stream_bytes: checkpoint
                .output_stream_bytes
                .max(checkpoint.buffer.len() as u64),
            last_output_at: std::time::Instant::now(),
            title_tracker,
        })
    }
}
