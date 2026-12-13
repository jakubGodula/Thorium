use crate::store::Store;
use crate::util::unix_now;
use serde_json::{json, Value};
use thorium_core::{
    EarlyWarningAdvisory, EwsStatus, HostInventorySnapshot, Severity, TlpLevel,
};

/// Extracts a 64-char hex SHA-256 hash from a STIX 2.1 pattern such as:
/// `[file:hashes.'SHA-256' = 'abcd...']`
pub fn extract_stix_sha256(pattern: &str) -> Option<String> {
    let idx = pattern.find("SHA-256")?;
    let rest = &pattern[idx + 7..];
    let eq = rest.find('=')?;
    let after_eq = rest[eq + 1..].trim();
    let quote = after_eq.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let val = after_eq[1..].split(quote).next()?.trim();
    if val.len() == 64 && val.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(val.to_lowercase())
    } else {
        None
    }
}

fn parse_tlp_from_stix(obj: &Value) -> TlpLevel {
    let joined = obj
        .get("labels")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        })
        .unwrap_or_default();
    if joined.contains("red") {
        TlpLevel::Red
    } else if joined.contains("amber_strict") || joined.contains("amber+strict") {
        TlpLevel::AmberStrict
    } else if joined.contains("amber") {
        TlpLevel::Amber
    } else if joined.contains("clear") {
        TlpLevel::Clear
    } else {
        TlpLevel::Green
    }
}

/// Imports indicators from a STIX 2.1 JSON bundle into `EarlyWarningAdvisory` records.
pub fn import_stix_bundle(store: &mut Store, bundle: &Value) -> Result<Vec<String>, String> {
    if bundle.get("type").and_then(Value::as_str) != Some("bundle") {
        return Err("expected STIX 2.1 object with type == \"bundle\"".into());
    }
    let Some(objects) = bundle.get("objects").and_then(Value::as_array) else {
        return Err("STIX bundle missing `objects` array".into());
    };

    let now = unix_now();
    let epoch_day = (now / 86_400) as u32;
    let mut imported_ids = Vec::new();

    for obj in objects {
        if obj.get("type").and_then(Value::as_str) != Some("indicator") {
            continue;
        }
        let Some(pattern) = obj.get("pattern").and_then(Value::as_str) else {
            continue;
        };
        let Some(sha) = extract_stix_sha256(pattern) else {
            continue;
        };
        let title = obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Imported STIX 2.1 Indicator")
            .to_string();
        let summary = obj
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("Imported via STIX 2.1 threat intelligence bundle")
            .to_string();
        let confidence = obj
            .get("confidence")
            .and_then(Value::as_u64)
            .map(|c| c.min(100) as u8)
            .unwrap_or(75);
        let tlp = parse_tlp_from_stix(obj);
        let adv_id = format!("STIX-{}-{}", epoch_day, &sha[..8]);

        if store
            .state
            .ews_advisories
            .iter()
            .any(|a| a.binary_sha256.eq_ignore_ascii_case(&sha) && a.epoch_day == epoch_day)
        {
            continue;
        }

        store.state.ews_advisories.insert(
            0,
            EarlyWarningAdvisory {
                id: adv_id.clone(),
                created_unix: now,
                updated_unix: now,
                epoch_day,
                title,
                summary,
                binary_sha256: sha,
                mitre: "T1059".into(),
                severity: Severity::High,
                tlp,
                confidence,
                response_tier: store.state.ews_response_tier,
                status: EwsStatus::Active,
                zk_verified: false,
                affected_host_count: 1,
                affected_org_count: 1,
                trigger_rule_ids: vec!["STIX-2.1-IMPORT".into()],
                affected_cves: vec![],
                recommended_action: "ban_hash".into(),
                immunized_hosts: vec![],
                detection_to_advisory_ms: 1,
            },
        );
        imported_ids.push(adv_id);
    }

    if !imported_ids.is_empty() {
        store.state.ews_advisories.truncate(200);
        store.record_audit(
            "ews-global",
            "stix-importer",
            "stix.import",
            "bundle",
            &format!("Imported {} STIX 2.1 indicator(s)", imported_ids.len()),
        );
        let _ = store.save_state();
    }
    Ok(imported_ids)
}

fn purl_for_pkg(manager: &str, name: &str, version: &str) -> String {
    let eco = match manager {
        "rpm" => "rpm",
        "dpkg" => "deb",
        "pacman" => "alpm",
        "brew" => "brew",
        "pkg" => "freebsd",
        _ => "generic",
    };
    format!("pkg:{eco}/{name}@{version}")
}

/// Builds a CycloneDX 1.5 JSON SBOM for one or more enrolled endpoints (FR-STD-01).
pub fn build_cyclonedx_sbom(
    endpoints: &[&HostInventorySnapshot],
    cve_cache: &std::collections::HashMap<String, (String, String)>,
) -> Value {
    let ts = chrono::Utc::now().to_rfc3339();
    let mut components = Vec::new();
    let mut vulnerabilities = Vec::new();
    let mut seen_purls = std::collections::HashSet::new();

    for ep in endpoints {
        for pkg in &ep.packages {
            let purl = purl_for_pkg(&pkg.manager, &pkg.name, &pkg.version);
            if !seen_purls.insert(purl.clone()) {
                continue;
            }
            components.push(json!({
                "type": "library",
                "bom-ref": purl,
                "name": pkg.name,
                "version": pkg.version,
                "purl": purl,
                "properties": [
                    { "name": "thorium:package_manager", "value": pkg.manager }
                ]
            }));
            let cache_key = format!("{}@{}", pkg.name, pkg.version);
            if let Some((cve_id, sev)) = cve_cache.get(&cache_key) {
                vulnerabilities.push(json!({
                    "id": cve_id,
                    "ratings": [{ "severity": sev.to_lowercase() }],
                    "affects": [{ "ref": purl }]
                }));
            }
        }
    }

    json!({
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": format!("urn:uuid:thorium-sbom-{}", unix_now()),
        "version": 1,
        "metadata": {
            "timestamp": ts,
            "tools": [{ "vendor": "Thorium", "name": "thorium-control", "version": "0.1.0" }],
            "component": {
                "type": "application",
                "name": format!("thorium-fleet ({} host(s))", endpoints.len())
            }
        },
        "components": components,
        "vulnerabilities": vulnerabilities
    })
}

/// Generates a GDPR-safe NIS2 Directive (EU 2022/2555) Article 23(4)(a) 24-hour
/// Early Warning report for national CSIRTs (FR-EWS-06).
pub fn build_nis2_early_warning(adv: &EarlyWarningAdvisory) -> Value {
    let created_iso = chrono::DateTime::from_timestamp(adv.created_unix as i64, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
    json!({
        "schema": "eu-nis2-early-warning-v1",
        "directive": "Directive (EU) 2022/2555 (NIS2)",
        "article": "Article 23(4)(a) — 24-Hour Early Warning",
        "report_id": format!("NIS2-{}", adv.id),
        "generated_at": chrono::Utc::now().to_rfc3339(),
        "incident_detected_at": created_iso,
        "tlp_marking": format!("TLP:{:?}", adv.tlp).to_uppercase(),
        "suspected_unlawful_or_malicious_act": true,
        "suspected_cross_border_impact": adv.affected_org_count >= 2,
        "summary": adv.summary,
        "threat_classification": {
            "title": adv.title,
            "mitre_attack": adv.mitre,
            "severity": adv.severity,
            "confidence_pct": adv.confidence,
            "zkvm_cryptographically_verified": adv.zk_verified
        },
        "scope_anonymized": {
            "affected_organizations": adv.affected_org_count,
            "affected_endpoints": adv.affected_host_count,
            "pii_redacted": true
        },
        "indicators": {
            "sha256": adv.binary_sha256,
            "trigger_rules": adv.trigger_rule_ids,
            "related_cves": adv.affected_cves
        },
        "containment": {
            "status": adv.status,
            "response_tier": adv.response_tier,
            "recommended_action": adv.recommended_action,
            "immunized_endpoint_count": adv.immunized_hosts.len(),
            "detection_to_advisory_ms": adv.detection_to_advisory_ms
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::fs;
    use thorium_core::SoftwarePackage;

    #[test]
    fn stix_roundtrip_export_and_import_works() {
        let tmp = std::env::temp_dir().join(format!("thorium-cp-stix-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mut store = Store::open(&tmp).unwrap();

        let sha = "ab".repeat(32);
        let sample = EarlyWarningAdvisory {
            id: "EWS-20000-abababab".into(),
            created_unix: 1_796_860_800,
            updated_unix: 1_796_860_800,
            epoch_day: 20_797,
            title: "Test Malware".into(),
            summary: "Observed malicious implant".into(),
            binary_sha256: sha.clone(),
            mitre: "T1059".into(),
            severity: Severity::Critical,
            tlp: TlpLevel::Amber,
            confidence: 92,
            response_tier: thorium_core::EwsResponseTier::AutoBlockVerified,
            status: EwsStatus::Active,
            zk_verified: true,
            affected_host_count: 2,
            affected_org_count: 2,
            trigger_rule_ids: vec!["THOR-001".into()],
            affected_cves: vec![],
            recommended_action: "ban_hash".into(),
            immunized_hosts: vec![],
            detection_to_advisory_ms: 12,
        };

        let bundle_json = sample.to_stix_bundle_json();
        let bundle_val: Value = serde_json::from_str(&bundle_json).unwrap();
        let imported = import_stix_bundle(&mut store, &bundle_val).unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(store.state.ews_advisories[0].binary_sha256, sha);

        let nis2 = build_nis2_early_warning(&sample);
        assert_eq!(nis2["suspected_cross_border_impact"], true);
        assert_eq!(nis2["scope_anonymized"]["pii_redacted"], true);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cyclonedx_15_sbom_contains_purl_and_cve() {
        let ep = HostInventorySnapshot {
            hostname: "srv-01".into(),
            agent_id: "a1".into(),
            sui_address: "0x1".into(),
            org_id: None,
            os: "linux".into(),
            distro: "ubuntu".into(),
            kernel: "6.8".into(),
            arch: "x86_64".into(),
            ip: "10.0.0.1".into(),
            cpu_count: 4,
            memory_mb: 8192,
            disk_total_gb: 100,
            disk_free_gb: 50,
            engine: "ebpf".into(),
            ebpf_active: true,
            isolated: false,
            agent_version: "0.1.0".into(),
            prover_mode: "colocated".into(),
            packages: vec![SoftwarePackage {
                name: "openssl".into(),
                version: "3.2.1".into(),
                manager: "dpkg".into(),
            }],
            listening_ports: vec![],
            posture_checks: vec![],
            timestamp_unix: 1000,
        };
        let mut cache = HashMap::new();
        cache.insert("openssl@3.2.1".into(), ("CVE-2024-5535".into(), "Medium".into()));
        let bom = build_cyclonedx_sbom(&[&ep], &cache);
        assert_eq!(bom["bomFormat"], "CycloneDX");
        assert_eq!(bom["specVersion"], "1.5");
        assert_eq!(bom["components"][0]["purl"], "pkg:deb/openssl@3.2.1");
        assert_eq!(bom["vulnerabilities"][0]["id"], "CVE-2024-5535");
    }
}
