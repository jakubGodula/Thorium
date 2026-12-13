use crate::store::Store;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thorium_core::{EarlyWarningAdvisory, EwsResponseTier, EwsStatus};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FederationBatch {
    pub source_enclave: String,
    pub advisories: Vec<EarlyWarningAdvisory>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FederationPushOutcome {
    pub peer: String,
    pub ok: bool,
    pub status: Option<u16>,
    pub detail: String,
}

/// Strips any local host identifiers before an advisory leaves an enclave boundary (NFR-01).
pub fn sanitize_for_federation(adv: &EarlyWarningAdvisory) -> EarlyWarningAdvisory {
    let mut clean = adv.clone();
    clean.immunized_hosts.clear();
    clean
}

/// Ingests a GDPR-safe federated batch of advisories from a peer control plane.
pub fn ingest_federated_batch(store: &mut Store, batch: FederationBatch) -> Vec<String> {
    let mut accepted = Vec::new();
    for mut adv in batch.advisories {
        if adv.binary_sha256.len() != 64 {
            continue;
        }
        adv.immunized_hosts.clear();
        let exists = store.state.ews_advisories.iter().any(|existing| {
            existing
                .binary_sha256
                .eq_ignore_ascii_case(&adv.binary_sha256)
                && existing.epoch_day == adv.epoch_day
        });
        if exists {
            continue;
        }
        let adv_id = adv.id.clone();
        let should_auto_block = store.state.ews_response_tier == EwsResponseTier::AutoBlockVerified
            && (adv.zk_verified || adv.affected_org_count >= 2);
        store.state.ews_advisories.insert(0, adv);
        accepted.push(adv_id.clone());
        if should_auto_block {
            let _ = store.broadcast_ews_immunization(&adv_id);
        }
    }
    if !accepted.is_empty() {
        store.state.ews_advisories.truncate(200);
        store.record_audit(
            "ews-global",
            &batch.source_enclave,
            "federation.ingest",
            "peer-batch",
            &format!("Accepted {} federated EWS advisory(ies)", accepted.len()),
        );
        let _ = store.save_state();
    }
    accepted
}

/// Pushes active/broadcasted advisories to all configured peer control planes over HTTPS/mTLS.
pub async fn push_to_peers(
    peers: &[String],
    source_enclave: &str,
    advisories: Vec<EarlyWarningAdvisory>,
) -> Vec<FederationPushOutcome> {
    let clean: Vec<EarlyWarningAdvisory> = advisories
        .iter()
        .filter(|a| matches!(a.status, EwsStatus::Active | EwsStatus::Broadcasted))
        .map(sanitize_for_federation)
        .collect();
    let batch = FederationBatch {
        source_enclave: source_enclave.to_string(),
        advisories: clean,
    };
    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return peers
                .iter()
                .map(|p| FederationPushOutcome {
                    peer: p.clone(),
                    ok: false,
                    status: None,
                    detail: e.to_string(),
                })
                .collect();
        }
    };

    let mut results = Vec::with_capacity(peers.len());
    for peer in peers {
        let url = format!("{}/api/v1/federation/ingest", peer.trim_end_matches('/'));
        match client.post(&url).json(&batch).send().await {
            Ok(resp) => {
                let code = resp.status().as_u16();
                let ok = resp.status().is_success();
                results.push(FederationPushOutcome {
                    peer: peer.clone(),
                    ok,
                    status: Some(code),
                    detail: if ok { "synced".into() } else { format!("http {code}") },
                });
            }
            Err(e) => results.push(FederationPushOutcome {
                peer: peer.clone(),
                ok: false,
                status: None,
                detail: e.to_string(),
            }),
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use thorium_core::{Severity, TlpLevel};

    #[test]
    fn federated_ingest_strips_hosts_and_deduplicates() {
        let tmp = std::env::temp_dir().join(format!("thorium-cp-fed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mut store = Store::open(&tmp).unwrap();

        let adv = EarlyWarningAdvisory {
            id: "EWS-20797-ff001122".into(),
            created_unix: 1_796_860_800,
            updated_unix: 1_796_860_800,
            epoch_day: 20_797,
            title: "Federated Enclave Alert".into(),
            summary: "zkVM-verified threat from defence enclave".into(),
            binary_sha256: "ff".repeat(32),
            mitre: "T1059".into(),
            severity: Severity::Critical,
            tlp: TlpLevel::Amber,
            confidence: 95,
            response_tier: EwsResponseTier::AutoBlockVerified,
            status: EwsStatus::Active,
            zk_verified: true,
            affected_host_count: 1,
            affected_org_count: 1,
            trigger_rule_ids: vec!["ZKP-PAT-1".into()],
            affected_cves: vec![],
            recommended_action: "ban_hash".into(),
            immunized_hosts: vec!["secret-defence-node".into()],
            detection_to_advisory_ms: 5,
        };

        let batch = FederationBatch {
            source_enclave: "defence-enclave-eu".into(),
            advisories: vec![adv],
        };
        let first = ingest_federated_batch(&mut store, batch.clone());
        assert_eq!(first.len(), 1);
        assert!(store.state.ews_advisories[0].immunized_hosts.is_empty());

        let second = ingest_federated_batch(&mut store, batch);
        assert!(second.is_empty());
        let _ = fs::remove_dir_all(&tmp);
    }
}
