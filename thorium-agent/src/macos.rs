use crate::engine::EnforcementEngine;
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::net::Ipv4Addr;
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, RwLock};

const ESF_SOCKET_PATH: &str = "/var/run/thorium/esf.sock";

/// macOS enforcement engine:
/// - Pre-execution blocking via Apple Endpoint Security (`ES_EVENT_TYPE_AUTH_EXEC`) IPC
/// - Network isolation via `pfctl` anchor (`thorium-isolation`) preserving allowlisted IPs
pub struct MacOsEngine {
    blocked_hashes: Arc<RwLock<HashSet<[u8; 32]>>>,
    esf_active: bool,
}

impl MacOsEngine {
    pub fn new() -> Self {
        let blocked_hashes = Arc::new(RwLock::new(HashSet::new()));
        let esf_active = Self::spawn_esf_ipc_server(Arc::clone(&blocked_hashes)).is_ok();
        Self {
            blocked_hashes,
            esf_active,
        }
    }

    /// Spawns a local Unix socket server (`/var/run/thorium/esf.sock`) answering
    /// `<sha256_hex>\n` verdict queries from the `ThoriumESF` Swift helper.
    fn spawn_esf_ipc_server(hashes: Arc<RwLock<HashSet<[u8; 32]>>>) -> Result<()> {
        let sock = Path::new(ESF_SOCKET_PATH);
        if let Some(parent) = sock.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if sock.exists() {
            let _ = std::fs::remove_file(sock);
        }
        let listener = UnixListener::bind(sock)?;
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let hashes = Arc::clone(&hashes);
                std::thread::spawn(move || {
                    let Ok(write_stream) = stream.try_clone() else { return };
                    let mut reader = BufReader::new(stream);
                    let mut writer = write_stream;
                    let mut line = String::new();
                    while reader.read_line(&mut line).unwrap_or(0) > 0 {
                        let trimmed = line.trim();
                        let deny = hex::decode(trimmed)
                            .ok()
                            .and_then(|b| <[u8; 32]>::try_from(b).ok())
                            .map(|h| hashes.read().map(|s| s.contains(&h)).unwrap_or(false))
                            .unwrap_or(false);
                        let _ = writer.write_all(if deny { b"DENY\n" } else { b"ALLOW\n" });
                        line.clear();
                    }
                });
            }
        });
        Ok(())
    }

    pub fn should_block_binary(&self, path: &Path) -> bool {
        let Ok(bytes) = std::fs::read(path) else {
            return false;
        };
        let digest: [u8; 32] = Sha256::digest(&bytes).into();
        self.blocked_hashes
            .read()
            .map(|s| s.contains(&digest))
            .unwrap_or(false)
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

    pub fn ensure_pf_anchor() -> Result<()> {
        let _ = Command::new("pfctl").arg("-e").status();
        let pf_conf = std::fs::read_to_string("/etc/pf.conf").unwrap_or_default();
        if !pf_conf.contains("thorium-isolation") {
            let mut updated = pf_conf;
            updated.push_str("\nanchor \"thorium-isolation\"\n");
            let _ = std::fs::write("/etc/pf.conf", updated);
            let _ = Command::new("pfctl").args(["-f", "/etc/pf.conf"]).status();
        }
        Ok(())
    }
}

impl EnforcementEngine for MacOsEngine {
    fn is_kernel_active(&self) -> bool {
        self.esf_active
    }

    fn sync_blocked_hashes(&mut self, hashes: &[[u8; 32]]) -> Result<()> {
        if let Ok(mut guard) = self.blocked_hashes.write() {
            for h in hashes {
                guard.insert(*h);
            }
        }
        Ok(())
    }

    fn configure_isolation(&mut self, isolate: bool, allow_ips: &[Ipv4Addr]) -> Result<()> {
        Self::ensure_pf_anchor()?;
        let rules = Self::render_pf_anchor_rules(isolate, allow_ips);
        if isolate {
            let mut child = Command::new("pfctl")
                .args(["-a", "thorium-isolation", "-f", "-"])
                .stdin(std::process::Stdio::piped())
                .spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(rules.as_bytes())?;
            }
            let _ = child.wait()?;
        } else {
            let _ = Command::new("pfctl")
                .args(["-a", "thorium-isolation", "-F", "all"])
                .status();
        }
        Ok(())
    }
}
