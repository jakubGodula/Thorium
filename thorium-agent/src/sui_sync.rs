use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SyncedRegistryState {
    pub verified_binary_count: u64,
    pub next_rule_id: u64,
    pub blocked_hashes: Vec<[u8; 32]>,
}

/// Fetches the `GlobalRegistry` object from Sui `devnet` JSON-RPC.
pub async fn sync_from_sui_rpc(
    rpc_url: &str,
    global_registry_id: &str,
) -> Result<SyncedRegistryState> {
    let client = reqwest::Client::new();
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "sui_getObject",
        "params": [
            global_registry_id,
            { "showContent": true }
        ]
    });

    let resp: serde_json::Value = client.post(rpc_url).json(&body).send().await?.json().await?;

    let fields = &resp["result"]["data"]["content"]["fields"];
    let verified_binary_count = fields["verified_binary_count"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let next_rule_id = fields["next_rule_id"]
        .as_str()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(1);

    Ok(SyncedRegistryState {
        verified_binary_count,
        next_rule_id,
        blocked_hashes: Vec::new(),
    })
}

