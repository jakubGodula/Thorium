use crate::engine::EnforcementEngine;
use anyhow::Result;
use std::collections::HashSet;
use std::net::Ipv4Addr;
use std::process::Command;

/// Windows enforcement engine:
/// - Pre-execution blocking via WDAC / AppLocker hash rules (v1) or signed Minifilter (v2)
/// - Network isolation via Windows Firewall / WFP allowlisting Sui RPC, prover, and UI `wss://`
pub struct WindowsEngine {
    blocked_hashes: HashSet<[u8; 32]>,
    wfp_session: Option<*mut core::ffi::c_void>,
}

unsafe impl Send for WindowsEngine {}

impl WindowsEngine {
    pub fn new() -> Self {
        let wfp_session = crate::windows_etw::open_dynamic_wfp_session().ok();
        Self {
            blocked_hashes: HashSet::new(),
            wfp_session,
        }
    }

    /// Generates a WDAC-compatible deny hash list snippet for blocked SHA-256 hashes.
    pub fn render_wdac_deny_rules(&self) -> String {
        let mut out = String::from(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<SiPolicy xmlns=\"urn:schemas-microsoft-com:sipolicy\">\n  <FileRules>\n",
        );
        for (idx, h) in self.blocked_hashes.iter().enumerate() {
            out.push_str(&format!(
                "    <Deny ID=\"ID_DENY_THORIUM_{idx}\" FriendlyName=\"Thorium Blocked Binary\" Hash=\"{}\" />\n",
                hex::encode(h).to_uppercase()
            ));
        }
        out.push_str("  </FileRules>\n</SiPolicy>\n");
        out
    }

    /// Writes the WDAC policy XML and attempts to compile & apply it via `ConvertFrom-CIPolicy` + `CiTool.exe`.
    pub fn apply_wdac_policy(&self) -> Result<()> {
        if self.blocked_hashes.is_empty() {
            return Ok(());
        }
        let dir = std::path::Path::new(r"C:\ProgramData\Thorium");
        std::fs::create_dir_all(dir)?;
        let xml_path = dir.join("thorium-wdac.xml");
        let cip_path = dir.join("thorium-wdac.cip");
        std::fs::write(&xml_path, self.render_wdac_deny_rules())?;

        let ps_cmd = format!(
            "ConvertFrom-CIPolicy -XmlFilePath '{}' -BinaryFilePath '{}'",
            xml_path.display(),
            cip_path.display()
        );
        let status = Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps_cmd])
            .status()?;
        if status.success() {
            let _ = Command::new("CiTool.exe")
                .args(["--update-policy", &cip_path.to_string_lossy()])
                .status();
        }
        Ok(())
    }
}

impl Drop for WindowsEngine {
    fn drop(&mut self) {
        if let Some(handle) = self.wfp_session.take() {
            crate::windows_etw::close_wfp_session(handle);
        }
    }
}

impl EnforcementEngine for WindowsEngine {
    fn is_kernel_active(&self) -> bool {
        self.wfp_session.is_some()
    }

    fn sync_blocked_hashes(&mut self, hashes: &[[u8; 32]]) -> Result<()> {
        for h in hashes {
            self.blocked_hashes.insert(*h);
        }
        let _ = self.apply_wdac_policy();
        Ok(())
    }

    fn configure_isolation(&mut self, isolate: bool, allow_ips: &[Ipv4Addr]) -> Result<()> {
        if isolate {
            let _ = Command::new("netsh")
                .args([
                    "advfirewall",
                    "set",
                    "allprofiles",
                    "firewallpolicy",
                    "blockinbound,blockoutbound",
                ])
                .status();
            for (idx, ip) in allow_ips.iter().enumerate() {
                let _ = Command::new("netsh")
                    .args([
                        "advfirewall",
                        "firewall",
                        "add",
                        "rule",
                        &format!("name=ThoriumAllow{idx}"),
                        "dir=out",
                        "action=allow",
                        &format!("remoteip={ip}"),
                    ])
                    .status();
            }
        } else {
            let _ = Command::new("netsh")
                .args([
                    "advfirewall",
                    "set",
                    "allprofiles",
                    "firewallpolicy",
                    "blockinbound,allowoutbound",
                ])
                .status();
        }
        Ok(())
    }
}

