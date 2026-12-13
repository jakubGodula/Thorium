use super::*;
use std::fs;
use thorium_core::telemetry::{
    AlertStatus, DiagnosticAction, EwsStatus, HostInventorySnapshot, LiveResponseCommand, Severity,
    SiemCategory, SiemTelemetryEvent, TlpLevel,
};

#[test]
fn rule_engine_generates_alert_on_ebpf_block() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();
    let ev = SiemTelemetryEvent {
        id: "1".into(),
        timestamp_unix: 1000,
        hostname: "thorium-test-alma10".into(),
        category: SiemCategory::EbpfBlock,
        severity: Severity::Critical,
        action: "exec_blocked".into(),
        actor: "root".into(),
        binary_path: "/tmp/evil.sh".into(),
        binary_sha256: "deadbeef".into(),
        pid: 42,
        ppid: 1,
        summary: "Blocked /tmp/evil.sh".into(),
        raw_json: "{}".into(),
    };
    let alerts = store.ingest_telemetry(ev).unwrap();
    assert!(!alerts.is_empty());
    assert_eq!(store.state.alerts.len(), alerts.len());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn duplicate_event_id_does_not_duplicate_alerts() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-dedup-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();
    let ev = SiemTelemetryEvent {
        id: "dup-1".into(),
        timestamp_unix: 1000,
        hostname: "host-a".into(),
        category: SiemCategory::EbpfBlock,
        severity: Severity::Critical,
        action: "exec_blocked".into(),
        actor: "root".into(),
        binary_path: "/tmp/evil.sh".into(),
        binary_sha256: "deadbeef".into(),
        pid: 42,
        ppid: 1,
        summary: "Blocked".into(),
        raw_json: "{}".into(),
    };
    store.ingest_telemetry(ev.clone()).unwrap();
    let count_after_first = store.state.alerts.len();
    store.ingest_telemetry(ev).unwrap();
    assert_eq!(store.state.alerts.len(), count_after_first);
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn unknown_ids_return_false_or_none_without_error() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-unk-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();
    assert!(!store.set_alert_status("NOPE", AlertStatus::Resolved).unwrap());
    assert_eq!(store.toggle_rule("NOPE").unwrap(), None);
    assert_eq!(store.toggle_playbook("NOPE").unwrap(), None);
    assert!(store.drain_commands("unknown-host").unwrap().is_empty());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn command_queue_drains_once_and_corrupt_state_recovers() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-cmd-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    {
        let mut store = Store::open(&tmp).unwrap();
        store
            .queue_command(
                "host-a",
                LiveResponseCommand::CollectInventory {
                    command_id: "c1".into(),
                },
            )
            .unwrap();
        let first = store.drain_commands("host-a").unwrap();
        assert_eq!(first.len(), 1);
        let second = store.drain_commands("host-a").unwrap();
        assert!(second.is_empty());
    }
    fs::write(tmp.join("state.json"), "{not-valid-json").unwrap();
    fs::write(tmp.join("events.jsonl"), "bad-line\n").unwrap();
    let recovered = Store::open(&tmp).unwrap();
    assert!(!recovered.state.rules.is_empty());
    assert!(recovered.events.is_empty());
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn live_response_command_variants_roundtrip_json() {
    let cmds = vec![
        LiveResponseCommand::IsolateHost { command_id: "1".into(), isolate: true },
        LiveResponseCommand::KillProcess { command_id: "2".into(), pid: 999 },
        LiveResponseCommand::BanHash { command_id: "3".into(), sha256_hex: "aa".repeat(32) },
        LiveResponseCommand::CollectInventory { command_id: "4".into() },
        LiveResponseCommand::RunDiagnostic { command_id: "5".into(), action: DiagnosticAction::KernelLsm },
        LiveResponseCommand::QuarantineFile { command_id: "6".into(), path: "/tmp/x".into() },
    ];
    for cmd in cmds {
        let json = serde_json::to_string(&cmd).unwrap();
        let parsed: LiveResponseCommand = serde_json::from_str(&json).unwrap();
        assert_eq!(cmd, parsed);
    }
}

#[test]
fn enabled_auto_isolate_playbook_queues_command_on_critical_alert() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-pb-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();
    store.toggle_playbook("PB-01").unwrap();
    let ev = SiemTelemetryEvent {
        id: "crit-1".into(),
        timestamp_unix: 1000,
        hostname: "host-crit".into(),
        category: SiemCategory::EbpfBlock,
        severity: Severity::Critical,
        action: "exec_blocked".into(),
        actor: "root".into(),
        binary_path: "/tmp/evil.sh".into(),
        binary_sha256: "deadbeef".into(),
        pid: 42,
        ppid: 1,
        summary: "Blocked".into(),
        raw_json: "{}".into(),
    };
    store.ingest_telemetry(ev).unwrap();
    let cmds = store.drain_commands("host-crit").unwrap();
    assert_eq!(cmds.len(), 1);
    assert!(matches!(cmds[0], LiveResponseCommand::IsolateHost { isolate: true, .. }));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn case_lineage_walks_ppid_chain_and_trace_orders_events() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-lin-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();

    let scan_ev = SiemTelemetryEvent {
        id: "scan-1".into(),
        timestamp_unix: 1000,
        hostname: "host-lin".into(),
        category: SiemCategory::Process,
        severity: Severity::Info,
        action: "process_scan".into(),
        actor: "thorium-agent".into(),
        binary_path: "/opt/thorium/bin/thorium-agent".into(),
        binary_sha256: String::new(),
        pid: 100,
        ppid: 1,
        summary: "scan".into(),
        raw_json: serde_json::json!({
            "data": [
                { "pid": 1, "ppid": 0, "name": "systemd" },
                { "pid": 50, "ppid": 1, "name": "sshd" },
                { "pid": 200, "ppid": 50, "name": "bash" },
                { "pid": 4242, "ppid": 200, "name": "dropper" }
            ]
        })
        .to_string(),
    };
    store.ingest_telemetry(scan_ev).unwrap();

    let blk_ev = SiemTelemetryEvent {
        id: "blk-1".into(),
        timestamp_unix: 1005,
        hostname: "host-lin".into(),
        category: SiemCategory::EbpfBlock,
        severity: Severity::Critical,
        action: "exec_blocked".into(),
        actor: "root".into(),
        binary_path: "/tmp/dropper".into(),
        binary_sha256: "aa".repeat(32),
        pid: 4242,
        ppid: 200,
        summary: "blocked dropper".into(),
        raw_json: "{}".into(),
    };
    let alerts = store.ingest_telemetry(blk_ev).unwrap();
    let alert_id = &alerts[0].id;

    let lineage = store.get_case_lineage(alert_id);
    let names: Vec<&str> = lineage.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, vec!["systemd", "sshd", "bash", "dropper"]);

    assert!(store.add_case_note(alert_id, "analyst", "investigated lineage").unwrap());
    let trace = store.get_case_trace(alert_id);
    assert!(trace.iter().any(|t| t.kind == "detection"));
    assert!(trace.iter().any(|t| t.kind == "analyst_note"));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn structured_siem_query_and_sliding_window_correlation_work() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-corr-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();

    for i in 0..3 {
        let ev = SiemTelemetryEvent {
            id: format!("auth-{i}"),
            timestamp_unix: 2000 + i * 10,
            hostname: "ssh-bastion".into(),
            category: SiemCategory::Auth,
            severity: Severity::Medium,
            action: "auth_failed".into(),
            actor: "admin".into(),
            binary_path: "/usr/sbin/sshd".into(),
            binary_sha256: String::new(),
            pid: 500 + i as u32,
            ppid: 1,
            summary: "Invalid password".into(),
            raw_json: "{}".into(),
        };
        store.ingest_telemetry(ev).unwrap();
    }

    assert!(store.state.alerts.iter().any(|a| a.rule_id == "CORR-BRUTEFORCE"));
    assert_eq!(store.query_siem_events("host:ssh-bastion action:auth_failed").len(), 3);
    assert!(store.query_siem_events("host:other-host").is_empty());
    assert_eq!(store.siem_histogram().len(), 12);
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn group_policy_scopes_orgs_and_redacts_for_investigators() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-iam-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();

    store.state.orgs.insert(
        "0xorgA".into(),
        OrgRecord {
            org_id: "0xorgA".into(),
            name: "Acme".into(),
            owner: "0xowner".into(),
            admins: vec!["0xadmin".into()],
            groups: default_org_groups(),
            members: vec![OrgMember {
                account: "0xinvestigator".into(),
                alias: String::new(),
                group_id: 4,
                added_by: "0xowner".into(),
                joined_unix: 1,
            }],
            salt_hex: "ab".repeat(16),
            created_unix: 1,
        },
    );
    store.state.enrolled_hosts.insert("prod-db-01".into(), "0xorgA".into());

    assert_eq!(store.resolve_access("0xorgA", "0xowner").0, 0xFF);
    assert_eq!(store.resolve_access("0xorgA", "0xadmin").0, 0x7F);
    let (mask, anon, _) = store.resolve_access("0xorgA", "0xinvestigator");
    assert!(anon);
    assert_eq!(mask & PERM_LIVE_RESPONSE, 0);
    assert_eq!(store.resolve_access("0xorgA", "0xstranger").0, 0);
    assert_eq!(store.resolve_access("0xorgB", "0xowner").0, 0);

    assert!(store.host_belongs_to_org("prod-db-01", "0xorgA"));
    assert!(!store.host_belongs_to_org("prod-db-01", "0xorgB"));

    let ev = SiemTelemetryEvent {
        id: "e1".into(),
        timestamp_unix: 1,
        hostname: "prod-db-01".into(),
        category: SiemCategory::Process,
        severity: Severity::High,
        action: "exec_trace".into(),
        actor: "jakub".into(),
        binary_path: "/home/jakub/payload".into(),
        binary_sha256: "ab".repeat(32),
        pid: 10,
        ppid: 1,
        summary: "exec /home/jakub/payload on prod-db-01 from 10.0.4.12".into(),
        raw_json: "{}".into(),
    };
    let red = store.redact_siem_event("0xorgA", &ev);
    assert!(red.hostname.starts_with("node-"));
    assert_ne!(red.hostname, "prod-db-01");
    assert_eq!(red.hostname, store.redact_siem_event("0xorgA", &ev).hostname);
    assert!(red.actor.starts_with("subject-"));
    assert!(!red.summary.contains("jakub"));
    assert!(!red.summary.contains("prod-db-01"));
    assert!(!red.summary.contains("10.0.4.12"));
    assert_eq!(red.binary_sha256, ev.binary_sha256);
    assert_eq!(red.binary_path, "[redacted]/payload");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn invite_gate_blocks_uninvited_hosts_once_org_invite_exists() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-inv-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();

    assert!(store.is_host_allowed("uninvited-box"));

    store.state.org_invites.push(OrgInviteToken {
        token: "thor_inv_test123".into(),
        invite_hash_hex: "aa".repeat(32),
        org_id: "0x123".into(),
        org_name: "Acme".into(),
        owner_address: "0xabc".into(),
        package_id: "0xdef".into(),
        created_unix: 1000,
        expires_unix: 9999999999,
        redeemed_by_host: None,
        redeemed_sui_address: None,
        bonded_on_chain: false,
    });
    assert!(!store.is_host_allowed("uninvited-box"));

    store.state.enrolled_hosts.insert("invited-alma10".into(), "0x123".into());
    assert!(store.is_host_allowed("invited-alma10"));
    assert!(!store.is_host_allowed("uninvited-box"));

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn cross_org_burst_emits_ews_advisory_and_immunizes_peer_fleet() {
    let tmp = std::env::temp_dir().join(format!("thorium-cp-ews-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let mut store = Store::open(&tmp).unwrap();

    let mk_snap = |host: &str, org: &str| HostInventorySnapshot {
        hostname: host.into(),
        agent_id: format!("agent-{host}"),
        sui_address: "0x01".into(),
        org_id: Some(org.into()),
        os: "linux".into(),
        distro: "ubuntu".into(),
        kernel: "6.8.0".into(),
        arch: "x86_64".into(),
        ip: "10.0.0.10".into(),
        cpu_count: 4,
        memory_mb: 8192,
        disk_total_gb: 100,
        disk_free_gb: 50,
        engine: "ebpf".into(),
        ebpf_active: true,
        isolated: false,
        agent_version: "0.1.0".into(),
        prover_mode: "colocated".into(),
        packages: vec![],
        listening_ports: vec![],
        posture_checks: vec![],
        timestamp_unix: 1_796_860_800,
    };

    store.upsert_inventory(mk_snap("civ-grid-01", "org-civilian")).unwrap();
    store.upsert_inventory(mk_snap("def-soc-01", "org-defence")).unwrap();
    store.upsert_inventory(mk_snap("def-peer-02", "org-defence")).unwrap();

    let bad_hash = "de".repeat(32);
    let mk_ev = |id: &str, host: &str, ts: u64| SiemTelemetryEvent {
        id: id.into(),
        timestamp_unix: ts,
        hostname: host.into(),
        category: SiemCategory::EbpfBlock,
        severity: Severity::Critical,
        action: "exec_blocked".into(),
        actor: "root".into(),
        binary_path: "/tmp/implant".into(),
        binary_sha256: bad_hash.clone(),
        pid: 4242,
        ppid: 1,
        summary: "eBPF blocked unauthorized binary".into(),
        raw_json: "{}".into(),
    };

    store.ingest_telemetry(mk_ev("ev-1", "civ-grid-01", 1_796_860_800)).unwrap();
    assert!(store.state.ews_advisories.is_empty());

    store.ingest_telemetry(mk_ev("ev-2", "def-soc-01", 1_796_860_805)).unwrap();
    assert_eq!(store.state.ews_advisories.len(), 1);
    let adv = &store.state.ews_advisories[0];
    assert_eq!(adv.affected_org_count, 2);
    assert_eq!(adv.affected_host_count, 2);
    assert_eq!(adv.tlp, TlpLevel::Amber);
    assert_eq!(adv.status, EwsStatus::Broadcasted);
    assert!(adv.immunized_hosts.contains(&"def-peer-02".to_string()));

    let peer_cmds = store.drain_commands("def-peer-02").unwrap();
    assert!(peer_cmds.iter().any(|c| matches!(
        c,
        LiveResponseCommand::BanHash { sha256_hex, .. } if sha256_hex == &bad_hash
    )));

    let _ = fs::remove_dir_all(&tmp);
}
