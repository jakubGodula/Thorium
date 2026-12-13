use crate::engine::EnforcementEngine;
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::Command;

/// BSD enforcement engine (FreeBSD, OpenBSD, NetBSD, DragonFlyBSD):
/// - Binary hash allow/block tracking (paired with MAC/Veriexec where available)
/// - Network isolation via `pfctl` anchor (`thorium-isolation`)
pub struct BsdEngine {
    blocked_hashes: HashSet<[u8; 32]>,
    pf_available: bool,
}

impl BsdEngine {
    pub fn new() -> Self {
        let pf_available = Command::new("pfctl")
            .args(["-s", "info"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        Self {
            blocked_hashes: HashSet::new(),
            pf_available,
        }
    }

    #[allow(dead_code)]
    pub fn should_block_binary(&self, path: &Path) -> bool {
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        self.blocked_hashes.contains(&digest)
    }

    pub fn render_pf_anchor_rules(isolate: bool, allow_ips: &[Ipv4Addr]) -> String {
        if !isolate {
            return String::new();
        }
        let mut rules = String::from("block drop out all\n");
        for ip in allow_ips {
            rules.push_str(&format!("pass out quick proto tcp to {ip}\n"));
        }
        rules
    }
}

impl EnforcementEngine for BsdEngine {
    fn is_kernel_active(&self) -> bool {
        self.pf_available
    }

    fn sync_blocked_hashes(&mut self, hashes: &[[u8; 32]]) -> Result<()> {
        for h in hashes {
            self.blocked_hashes.insert(*h);
        }
        Ok(())
    }

    fn configure_isolation(&mut self, isolate: bool, allow_ips: &[Ipv4Addr]) -> Result<()> {
        if !isolate {
            let _ = Command::new("pfctl")
                .args(["-a", "thorium-isolation", "-F", "all"])
                .status();
            return Ok(());
        }
        let rules = Self::render_pf_anchor_rules(true, allow_ips);
        let tmp_rules = std::env::temp_dir().join("thorium-pf.conf");
        std::fs::write(&tmp_rules, rules)?;
        let _ = Command::new("pfctl").arg("-e").status();
        let _ = Command::new("pfctl")
            .args([
                "-a",
                "thorium-isolation",
                "-f",
                &tmp_rules.to_string_lossy(),
            ])
            .status();
        Ok(())
    }
}

