mod cases;
mod db;
mod ews;
mod redaction;
mod siem;
mod types;
mod zta;

#[cfg(test)]
mod tests;

pub use types::{
    default_org_groups, AuditEntry, CaseLogEntry, ControlPlaneState, OrgGroupPolicy,
    OrgInviteToken, OrgMember, OrgMemberInvite, OrgRecord, ProcessNode, PERM_ADD_NOTES,
    PERM_LIVE_RESPONSE, PERM_MANAGE_ADMINS, PERM_MANAGE_DETECTION, PERM_MANAGE_FLEET,
    PERM_MANAGE_USERS, PERM_TRIAGE_CASES, PERM_VIEW_TELEMETRY,
};

use anyhow::Result;
use db::EmbeddedDb;
use std::fs;
use std::path::{Path, PathBuf};
use thorium_core::rules::default_detection_rules;
use thorium_core::telemetry::{HostInventorySnapshot, SiemTelemetryEvent};

pub struct Store {
    pub(super) data_dir: PathBuf,
    pub(super) db: EmbeddedDb,
    pub state: ControlPlaneState,
    pub events: Vec<SiemTelemetryEvent>,
}

impl Store {
    pub fn open(data_dir: &Path) -> Result<Self> {
        fs::create_dir_all(data_dir)?;
        let db = EmbeddedDb::open(&data_dir.join("thorium.redb"))?;
        let state_path = data_dir.join("state.json");
        let events_path = data_dir.join("events.jsonl");

        let mut state: ControlPlaneState = if let Some(s) = db.load_state()? {
            s
        } else if state_path.exists() {
            let raw = fs::read_to_string(&state_path)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            ControlPlaneState::default()
        };
        if state.rules.is_empty() {
            state.rules = default_detection_rules();
        }

        let mut events = db.load_recent_events(2000)?;
        if events.is_empty() && events_path.exists() {
            let raw = fs::read_to_string(&events_path)?;
            for line in raw.lines() {
                if let Ok(ev) = serde_json::from_str::<SiemTelemetryEvent>(line) {
                    let _ = db.insert_event(&ev);
                    events.push(ev);
                }
            }
            if events.len() > 2000 {
                events.drain(0..(events.len() - 2000));
            }
            events.reverse();
        }

        Ok(Self {
            data_dir: data_dir.to_path_buf(),
            db,
            state,
            events,
        })
    }

    pub fn save_state(&self) -> Result<()> {
        self.db.save_state(&self.state)?;
        Ok(())
    }

    pub fn upsert_inventory(&mut self, snap: HostInventorySnapshot) -> Result<()> {
        self.state.endpoints.insert(snap.hostname.clone(), snap);
        self.save_state()
    }
}
