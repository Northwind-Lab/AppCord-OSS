/// Toggle an OS-appropriate background efficiency hint.
///
/// Windows uses EcoQoS via ProcessPowerThrottling. macOS is intentionally
/// system-managed so App Nap can apply naturally when the UI is hidden.
/// Linux is also left system-managed here rather than increasing niceness,
/// because an unprivileged process may be unable to restore its old priority.
pub fn set_background_efficiency(enabled: bool) -> Result<(), String> {
    platform_set_background_efficiency(enabled)
}

#[cfg(windows)]
fn platform_set_background_efficiency(enabled: bool) -> Result<(), String> {
    use std::ffi::c_void;
    use std::mem::size_of;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, SetProcessInformation, ProcessPowerThrottling,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE,
    };

    let state = if enabled {
        PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        }
    } else {
        // Return control to the Windows scheduler rather than forcing HighQoS.
        PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: 0,
            StateMask: 0,
        }
    };

    let ok = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const c_void,
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    };
    if ok == 0 {
        Err(format!(
            "SetProcessInformation(ProcessPowerThrottling) failed: {}",
            std::io::Error::last_os_error()
        ))
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn platform_set_background_efficiency(_enabled: bool) -> Result<(), String> {
    Ok(())
}
