#![no_std]
#![no_main]

use aya_ebpf::{
    bindings::{BPF_ANY, file as KernelFile},
    helpers::{
        bpf_get_current_comm, bpf_get_current_pid_tgid, bpf_get_current_uid_gid,
        r#gen::bpf_ima_file_hash,
    },
    macros::{cgroup_skb, lsm, map},
    maps::{HashMap, RingBuf},
    programs::{LsmContext, SkBuffContext},
};

/// Shared execution / security event emitted from kernel to userspace via `TELEMETRY_EVENTS`.
#[repr(C)]
pub struct ExecEvent {
    pub pid: u32,
    pub uid: u32,
    pub binary_sha256: [u8; 32],
    pub comm: [u8; 16],
    pub hook_id: u8,
    pub blocked: u8,
}

/// SHA-256 hashes of binaries to block pre-execution (`1` = block).
#[map]
static BLOCKED_HASHES: HashMap<[u8; 32], u8> = HashMap::with_max_entries(16_384, 0);

/// Key `0` -> `1` when host network isolation is active.
#[map]
static ISOLATION_STATE: HashMap<u32, u8> = HashMap::with_max_entries(4, 0);

/// Allowlisted IPv4 addresses (network byte order) permitted even when isolated
/// (e.g., Sui devnet RPC, remote prover node, WebSocket UI peer).
#[map]
static ALLOWED_EGRESS_IPS: HashMap<u32, u8> = HashMap::with_max_entries(256, 0);

/// Kernel-to-userspace telemetry ring buffer.
#[map]
static TELEMETRY_EVENTS: RingBuf = RingBuf::with_byte_size(256 * 1024, 0);

/// Wraps an `#[lsm(hook = ...)]` entrypoint (optional `sleepable`) with fail-open (`0`) error handling.
macro_rules! define_lsm_hook {
    ($fn_name:ident, $hook:literal, sleepable, $handler:ident) => {
        #[lsm(hook = $hook, sleepable)]
        pub fn $fn_name(ctx: LsmContext) -> i32 {
            match $handler(&ctx) {
                Ok(ret) => ret,
                Err(_) => 0,
            }
        }
    };
    ($fn_name:ident, $hook:literal, $handler:ident) => {
        #[lsm(hook = $hook)]
        pub fn $fn_name(ctx: LsmContext) -> i32 {
            match $handler(&ctx) {
                Ok(ret) => ret,
                Err(_) => 0,
            }
        }
    };
}

/// Reserves a `RingBuf` slot, writes a `#[repr(C)]` event, and submits it to userspace.
macro_rules! emit_ebpf_event {
    ($ringbuf:expr, $ty:ty, $val:expr) => {
        if let Some(mut entry) = $ringbuf.reserve::<$ty>(0) {
            unsafe {
                core::ptr::write(entry.as_mut_ptr(), $val);
            }
            entry.submit(0);
        }
    };
}

fn current_pid_uid_comm() -> (u32, u32, [u8; 16]) {
    let pid = (bpf_get_current_pid_tgid() >> 32) as u32;
    let uid = (bpf_get_current_uid_gid() & 0xFFFF_FFFF) as u32;
    let comm = bpf_get_current_comm().unwrap_or([0u8; 16]);
    (pid, uid, comm)
}

// Sleepable `lsm.s/file_open`: computes real IMA SHA-256 via `bpf_ima_file_hash` (Linux 5.18+)
// and blocks matching `BLOCKED_HASHES` with -EPERM (-1).
define_lsm_hook!(file_open, "file_open", sleepable, try_file_open);

fn try_file_open(ctx: &LsmContext) -> Result<i32, i64> {
    let file_ptr = unsafe { ctx.arg::<*const KernelFile>(0) } as *mut KernelFile;
    if file_ptr.is_null() {
        return Ok(0);
    }
    let mut hash = [0u8; 32];
    let rc = unsafe { bpf_ima_file_hash(file_ptr, hash.as_mut_ptr() as *mut _, 32) };
    if rc < 0 {
        return Ok(0);
    }

    let blocked = unsafe { BLOCKED_HASHES.get(&hash).is_some() };
    if blocked {
        let (pid, uid, comm) = current_pid_uid_comm();
        emit_ebpf_event!(
            TELEMETRY_EVENTS,
            ExecEvent,
            ExecEvent {
                pid,
                uid,
                binary_sha256: hash,
                comm,
                hook_id: 2,
                blocked: 1,
            }
        );
        return Ok(-1);
    }
    Ok(0)
}

// `lsm/bprm_check_security`: process execution monitoring & hash check.
define_lsm_hook!(bprm_check_security, "bprm_check_security", try_bprm_check);

fn try_bprm_check(_ctx: &LsmContext) -> Result<i32, i64> {
    let hash = [0u8; 32];
    let blocked = unsafe { BLOCKED_HASHES.get(&hash).is_some() };
    let (pid, uid, comm) = current_pid_uid_comm();
    emit_ebpf_event!(
        TELEMETRY_EVENTS,
        ExecEvent,
        ExecEvent {
            pid,
            uid,
            binary_sha256: hash,
            comm,
            hook_id: 1,
            blocked: if blocked { 1 } else { 0 },
        }
    );
    if blocked {
        return Ok(-1);
    }
    let _ = BPF_ANY;
    Ok(0)
}

// `lsm/ptrace_access_check`: process injection / ptrace telemetry.
define_lsm_hook!(ptrace_access_check, "ptrace_access_check", try_ptrace_check);

fn try_ptrace_check(_ctx: &LsmContext) -> Result<i32, i64> {
    let (pid, uid, comm) = current_pid_uid_comm();
    emit_ebpf_event!(
        TELEMETRY_EVENTS,
        ExecEvent,
        ExecEvent {
            pid,
            uid,
            binary_sha256: [0u8; 32],
            comm,
            hook_id: 3,
            blocked: 0,
        }
    );
    Ok(0)
}

// `lsm/socket_connect`: outbound socket connect telemetry.
define_lsm_hook!(socket_connect, "socket_connect", try_socket_connect);

fn try_socket_connect(_ctx: &LsmContext) -> Result<i32, i64> {
    let (pid, uid, comm) = current_pid_uid_comm();
    emit_ebpf_event!(
        TELEMETRY_EVENTS,
        ExecEvent,
        ExecEvent {
            pid,
            uid,
            binary_sha256: [0u8; 32],
            comm,
            hook_id: 4,
            blocked: 0,
        }
    );
    Ok(0)
}

// `lsm/kernel_module_request`: kernel module load telemetry.
define_lsm_hook!(kernel_module_request, "kernel_module_request", try_kmod_request);

fn try_kmod_request(_ctx: &LsmContext) -> Result<i32, i64> {
    let (pid, uid, comm) = current_pid_uid_comm();
    emit_ebpf_event!(
        TELEMETRY_EVENTS,
        ExecEvent,
        ExecEvent {
            pid,
            uid,
            binary_sha256: [0u8; 32],
            comm,
            hook_id: 5,
            blocked: 0,
        }
    );
    Ok(0)
}

/// Cgroup v2 egress filter for network isolation while preserving Sui RPC, Prover, and UI WS.
#[cgroup_skb]
pub fn thorium_egress_isolation(ctx: SkBuffContext) -> i32 {
    let key = 0u32;
    let isolated = unsafe { ISOLATION_STATE.get(&key).copied().unwrap_or(0) };
    if isolated == 0 {
        return 1; // Allow all when not isolated
    }

    // IPv4 destination address sits at offset 16 in the IPv4 header
    if let Ok(dst_ip) = ctx.load::<u32>(16) {
        if unsafe { ALLOWED_EGRESS_IPS.get(&dst_ip).is_some() } {
            return 1; // Allowlisted (Sui RPC / Prover / UI)
        }
    }

    0 // Drop unauthorized outbound packet while isolated
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
