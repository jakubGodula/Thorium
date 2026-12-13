use super::ControlPlaneState;
use anyhow::Result;
use std::path::Path;
use thorium_core::SiemTelemetryEvent;
use thorium_db::ThoriumDb;

/// Pure-Rust ACID embedded database backend (`thorium-db` / `redb`, zero C FFI).
pub struct EmbeddedDb {
    inner: ThoriumDb,
}

impl EmbeddedDb {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self {
            inner: ThoriumDb::open(path)?,
        })
    }

    pub fn load_state(&self) -> Result<Option<ControlPlaneState>> {
        self.inner.load_state("control_plane_state")
    }

    pub fn save_state(&self, state: &ControlPlaneState) -> Result<()> {
        self.inner.save_state("control_plane_state", state)
    }

    pub fn insert_event(&self, ev: &SiemTelemetryEvent) -> Result<()> {
        self.inner
            .insert_event(&ev.id, ev.timestamp_unix, &ev.hostname, ev)
    }

    pub fn load_recent_events(&self, limit: usize) -> Result<Vec<SiemTelemetryEvent>> {
        self.inner.load_recent_events(limit)
    }

    pub fn prune_events_before(&self, cutoff_unix: u64) -> Result<usize> {
        self.inner.prune_events_before(cutoff_unix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use thorium_core::{Severity, SiemCategory};

    #[test]
    fn pure_rust_redb_persists_state_and_indexed_events() {
        let tmp = std::env::temp_dir().join(format!("thorium-redb-ctrl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let db_path = tmp.join("thorium.redb");

        {
            let db = EmbeddedDb::open(&db_path).unwrap();
            let mut state = ControlPlaneState::default();
            state.zta_trust_threshold = 65;
            db.save_state(&state).unwrap();

            let ev = SiemTelemetryEvent {
                id: "redb-ev-1".into(),
                timestamp_unix: 1_796_860_900,
                hostname: "redb-node-01".into(),
                category: SiemCategory::Process,
                severity: Severity::High,
                action: "exec_trace".into(),
                actor: "root".into(),
                binary_path: "/tmp/test".into(),
                binary_sha256: "aa".repeat(32),
                pid: 42,
                ppid: 1,
                summary: "redb persistence test".into(),
                raw_json: "{}".into(),
            };
            db.insert_event(&ev).unwrap();
        }

        let reopened = EmbeddedDb::open(&db_path).unwrap();
        let loaded = reopened.load_state().unwrap().unwrap();
        assert_eq!(loaded.zta_trust_threshold, 65);
        let events = reopened.load_recent_events(10).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id, "redb-ev-1");
        assert_eq!(reopened.prune_events_before(1_796_860_999).unwrap(), 1);
        assert!(reopened.load_recent_events(10).unwrap().is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }
}
