//! Waiting out the moments in which a live host has no usable control file.

use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use serde::Deserialize;
use tokio::time::{sleep, timeout_at, Instant};

use super::{RuntimeHostRpcClient, CONTROL_FILE_NAME, RUNTIME_CONTROL_FILE_NAME};
use crate::terminal_host::protocol::PROTOCOL_VERSION;
use crate::terminal_host::runtime_owner::{
    live_owner_identity, refuse_duplicate_host, RuntimeOwnerIdentity,
};

/// How long a live owner may lack a usable control file before a client gives
/// up on it. A host owns its directory while it opens its stores, before it
/// publishes that file, and while it exits, after it removed the file. Opening
/// took up to half a second on a busy computer, so this leaves ample room.
const OWNER_SETTLE_TIMEOUT: Duration = Duration::from_secs(5);
const OWNER_RETRY_DELAY: Duration = Duration::from_millis(50);

impl RuntimeHostRpcClient {
    /// Connects to the host that owns `runtime_dir`. `None` means that no live
    /// process owns it, so the caller may start a host.
    ///
    /// Call it after an ordinary connect failed. It fails at once when the
    /// owner speaks another protocol version, and after a limit when it stays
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
            if Instant::now() >= deadline || speaks_another_protocol(runtime_dir, owner).await {
                return Err(refuse_duplicate_host(owner));
            }
            sleep(OWNER_RETRY_DELAY).await;
        }
        Ok(None)
    }
}

/// Whether the owner published a control file of another protocol version,
/// which no wait can change. The file must name the owner itself: a host that
/// crashed leaves its file behind for the one that is starting now.
async fn speaks_another_protocol(runtime_dir: &Path, owner: RuntimeOwnerIdentity) -> bool {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct PublishedHost {
        protocol_version: i64,
        pid: u32,
    }

    for name in [CONTROL_FILE_NAME, RUNTIME_CONTROL_FILE_NAME] {
        let Ok(contents) = tokio::fs::read(runtime_dir.join(name)).await else {
            continue;
        };
        // Empty or half written: the host may still be publishing it.
        let Ok(host) = serde_json::from_slice::<PublishedHost>(&contents) else {
            continue;
        };
        if host.pid == owner.pid && host.protocol_version != PROTOCOL_VERSION {
            return true;
        }
    }
    false
}
