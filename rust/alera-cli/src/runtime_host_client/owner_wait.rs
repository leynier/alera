//! Waiting out the moments in which a live host has no usable control file.

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use tokio::time::{sleep, timeout_at, Instant};

use super::RuntimeHostRpcClient;
use crate::terminal_host::runtime_owner::{live_owner_identity, refuse_duplicate_host};

/// How long a live owner may lack a usable control file before a client gives
/// up on it. A host owns its directory while it opens its stores, before it
/// publishes that file, and while it exits, after it removed the file. Opening
/// took up to half a second on a busy computer, so this leaves ample room
/// without holding up the refusal of an incompatible host for long.
const OWNER_SETTLE_TIMEOUT: Duration = Duration::from_secs(5);
const OWNER_RETRY_DELAY: Duration = Duration::from_millis(50);

impl RuntimeHostRpcClient {
    /// Connects to the host that owns `runtime_dir`. `None` means that no live
    /// process owns it, so the caller may start a host.
    ///
    /// Call it after an ordinary connect failed. It fails when the owner stays
    /// alive without becoming usable.
    pub(crate) async fn connect_to_live_owner(
        runtime_dir: &Path,
        required_capability: Option<&str>,
    ) -> Result<Option<Self>> {
        Self::connect_to_live_owner_within(runtime_dir, required_capability, OWNER_SETTLE_TIMEOUT)
            .await
    }

    pub(super) async fn connect_to_live_owner_within(
        runtime_dir: &Path,
        required_capability: Option<&str>,
        limit: Duration,
    ) -> Result<Option<Self>> {
        let deadline = Instant::now() + limit;
        while let Some(owner) = live_owner_identity(runtime_dir)? {
            let connect = Self::connect_with_capability(runtime_dir, required_capability);
            // A host that accepts but never answers may not outlast the limit.
            if let Ok(connected) = timeout_at(deadline, connect).await {
                if let Some(client) = connected? {
                    return Ok(Some(client));
                }
            }
            if Instant::now() >= deadline {
                return Err(refuse_duplicate_host(owner));
            }
            sleep(OWNER_RETRY_DELAY).await;
        }
        Ok(None)
    }
}
