use anyhow::Result;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::NetworkManagement::WindowsFilteringPlatform::{
    FwpmEngineClose0, FwpmEngineOpen0, FWPM_SESSION0, FWPM_SESSION_FLAG_DYNAMIC,
};

/// Opens a dynamic WFP engine session (`FWPM_SESSION_FLAG_DYNAMIC`) so any
/// isolation filters added by `thorium-agent` auto-clean if the process exits.
pub fn open_dynamic_wfp_session() -> Result<*mut core::ffi::c_void> {
    let mut session: FWPM_SESSION0 = unsafe { core::mem::zeroed() };
    session.flags = FWPM_SESSION_FLAG_DYNAMIC;
    let mut handle: *mut core::ffi::c_void = null_mut();
    // RPC_C_AUTHN_DEFAULT = 0xFFFFFFFF
    let status = unsafe { FwpmEngineOpen0(null_mut(), 0xFFFF_FFFF, null_mut(), &session, &mut handle) };
    anyhow::ensure!(
        status == ERROR_SUCCESS,
        "FwpmEngineOpen0 failed with status {status:#x}"
    );
    Ok(handle)
}

pub fn close_wfp_session(handle: *mut core::ffi::c_void) {
    if !handle.is_null() {
        unsafe {
            let _ = FwpmEngineClose0(handle);
        }
    }
}

