{ config, pkgs, ... }:

{
  # NixOS 24.05+ / 24.11+ VM configuration for Thorium Demo (Agent + Co-located/Remote Prover)
  # Build & run locally as a QEMU VM with:
  #   nixos-rebuild build-vm -I nixos-config=./demo/vms/nixos/configuration.nix
  #   ./result/bin/run-thorium-demo-vm

  networking.hostName = "thorium-demo";

  # Linux 6.6 LTS+ meets 5.18+ requirement for bpf_ima_file_hash, BPF LSM, and cgroup v2.
  boot.kernelPackages = pkgs.linuxPackages_6_6;
  boot.kernelParams = [
    "lsm=landlock,lockdown,yama,integrity,apparmor,bpf"
    "ima_policy=tcb"
  ];

  # Ensure bpffs is mounted for pinned eBPF maps/links
  fileSystems."/sys/fs/bpf" = {
    device = "bpffs";
    fsType = "bpf";
    options = [ "defaults" ];
  };

  environment.systemPackages = with pkgs; [
    bpftool
    openssl
    jq
    curl
    git
  ];

  # Open TLS 1.3 WebSocket UI port (9443) and remote prover port (8443)
  networking.firewall.allowedTCPPorts = [ 9443 8443 ];

  # Generate self-signed TLS 1.3 cert for wss:// on first boot
  systemd.services.thorium-tls-init = {
    description = "Generate self-signed TLS 1.3 cert for thorium-agent wss://";
    wantedBy = [ "multi-user.target" ];
    before = [ "thorium-agent.service" ];
    serviceConfig = {
      Type = "oneshot";
      RemainAfterExit = true;
    };
    script = ''
      mkdir -p /etc/thorium
      if [ ! -f /etc/thorium/ws-cert.pem ]; then
        ${pkgs.openssl}/bin/openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 \
          -keyout /etc/thorium/ws-key.pem -out /etc/thorium/ws-cert.pem \
          -days 30 -nodes -subj "/CN=thorium-demo"
        chmod 600 /etc/thorium/ws-key.pem
      fi
    '';
  };

  systemd.services.thorium-prover = {
    description = "Thorium zk Proof Generator (Co-located Mode)";
    wantedBy = [ "multi-user.target" ];
    serviceConfig = {
      ExecStart = "/opt/thorium/bin/thorium-prover --mode colocated serve";
      Restart = "on-failure";
      RuntimeDirectory = "thorium";
    };
  };

  systemd.services.thorium-agent = {
    description = "Thorium eBPF XDR Agent";
    wantedBy = [ "multi-user.target" ];
    after = [ "thorium-tls-init.service" "thorium-prover.service" "network-online.target" ];
    wants = [ "network-online.target" ];
    serviceConfig = {
      ExecStart = "/opt/thorium/bin/thorium-agent";
      Restart = "on-failure";
      AmbientCapabilities = [ "CAP_BPF" "CAP_PERFMON" "CAP_NET_ADMIN" "CAP_SYS_ADMIN" "CAP_DAC_READ_SEARCH" ];
    };
  };

  # Dev convenience for local VM access
  services.openssh.enable = true;
  users.users.thorium = {
    isNormalUser = true;
    extraGroups = [ "wheel" ];
    initialPassword = "thorium";
  };
  security.sudo.wheelNeedsPassword = false;

  system.stateVersion = "24.11";
}

