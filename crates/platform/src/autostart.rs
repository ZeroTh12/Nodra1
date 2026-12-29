//! Run-at-logon via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

use crate::bindings::*;
use crate::wide::{from_wide, to_wide};
use windows_core::{Error, PCWSTR, PWSTR, Result};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RRF_RT_REG_SZ: u32 = 0x0000_0002;

/// The release that is running owns login startup: an entry pointing at another copy (an
/// older version left in Downloads, a moved folder) is re-pointed here, so upgrading by
/// unzipping a new build and launching it is enough. Also adopts the previous product
/// name's entry and removes it only after the new one is written.
///
/// Startup goes through Task Scheduler's logon trigger when that works: Windows serialises
/// `Run` entries behind sign-in, which cost this app ~10 s of the user's desktop being wrong
/// (`after_explorer_s=9.9` in a measured session). The `Run` entry is then removed — leaving
/// both would start two copies that race for the single-instance mutex. Only when task
/// registration is refused (group policy) does the `Run` entry stay as the fallback.
pub fn reconcile_product(wanted: bool, development: bool) -> Result<()> {
    use pecofence_core::brand::{LEGACY_AUTOSTART, NAME};
    if crate::process::is_packaged() {
        return Ok(());
    }
    if development {
        return Ok(());
    }
    if !wanted {
        // Turning autostart off must clear every channel, or a task left behind keeps
        // starting the app against the user's wish.
        let _ = crate::startup_task::uninstall();
        if registered_path(NAME).is_some() {
            set_enabled(NAME, false, false)?;
        }
        if registered_path(LEGACY_AUTOSTART).is_some() {
            set_enabled(LEGACY_AUTOSTART, false, false)?;
        }
        return Ok(());
    }
    let portable = std::env::args().any(|a| a == "--portable");
    let exe = exe_path();
    // A task that points at another copy (a moved folder, an older release) is replaced: the
    // running release owns login startup. `/Create /F` overwrites, so one call covers both
    // "create" and "re-point".
    let task_ok = crate::startup_task::install(std::path::Path::new(&exe), portable);
    if task_ok {
        // One startup channel only: two entries race at logon and the loser must not open
        // Settings over the winner.
        if registered_path(NAME).is_some() {
            set_enabled(NAME, false, false)?;
        }
    } else {
        // Degraded: the task could not be registered, so keep the Run entry working.
        let current_ok = registered_path(NAME)
            .as_deref()
            .is_some_and(|path| same_executable(path, &exe));
        if !current_ok {
            set_enabled(NAME, true, portable)?;
        }
    }
    if registered_path(LEGACY_AUTOSTART).is_some() {
        set_enabled(LEGACY_AUTOSTART, false, false)?;
    }
    Ok(())
}

/// Explicit settings changes address both names, avoiding duplicate login launches.
///
/// Turning startup on registers the logon task and clears the `Run` entry (one channel only);
/// turning it off clears both. Store (MSIX) installs leave everything alone: the package
/// startup task owns autostart there.
pub fn set_product_enabled(enabled: bool, portable: bool) -> Result<()> {
    use pecofence_core::brand::{LEGACY_AUTOSTART, NAME};
    if crate::process::is_packaged() {
        return Ok(());
    }
    if enabled {
        let exe = exe_path();
        if crate::startup_task::install(std::path::Path::new(&exe), portable) {
            // The task is the fast channel; a Run entry beside it would start a second copy.
            if registered_path(NAME).is_some() {
                set_enabled(NAME, false, false)?;
            }
        } else {
            // Task registration refused: the Run entry keeps startup working.
            set_enabled(NAME, true, portable)?;
        }
    } else {
        let _ = crate::startup_task::uninstall();
        set_enabled(NAME, false, false)?;
    }
    if registered_path(LEGACY_AUTOSTART).is_some() {
        set_enabled(LEGACY_AUTOSTART, false, false)?;
    }
    Ok(())
}

/// Whether the startup entry starts this portable copy. An entry from 0.2.2 or earlier starts
/// it without `--portable`, which opens the %APPDATA% configuration at sign-in: it gets the
/// flag here.
pub fn adopt_portable_entry() -> bool {
    use pecofence_core::brand::NAME;
    let Some(command) = registered_command(NAME) else {
        return false;
    };
    if !same_executable(command_path(&command), &exe_path()) {
        return false;
    }
    if !command.contains("--portable") {
        match set_enabled(NAME, true, true) {
            Ok(()) => tracing::info!("startup entry of this portable copy gets --portable"),
            Err(e) => tracing::warn!(error = %e, "startup entry could not get --portable"),
        }
    }
    true
}

/// Whether two paths name the same file. Canonical paths first (case, 8.3 names, symlinks),
/// then a case-insensitive comparison when one of them no longer exists.
fn same_executable(a: &str, b: &str) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a.eq_ignore_ascii_case(b),
    }
}

/// Full path of the running executable.
pub fn exe_path() -> String {
    let mut buf = [0u16; 1024];
    // SAFETY: buffer length passed.
    let n = unsafe { GetModuleFileNameW(None, PWSTR(buf.as_mut_ptr()), buf.len() as u32) };
    from_wide(&buf[..n as usize])
}

fn open_run_key() -> Result<HKEY> {
    let key = to_wide(RUN_KEY);
    let mut hkey = HKEY::default();
    // SAFETY: out-pointer to a local; the key is closed by the caller.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            None,
            PCWSTR::null(),
            0,
            ACCESS_MASK((KEY_SET_VALUE | KEY_QUERY_VALUE) as u32),
            None,
            &mut hkey,
            None,
        )
    };
    if status.0 != 0 {
        return Err(win32_error(status.0 as u32));
    }
    Ok(hkey)
}

pub fn set_enabled(value_name: &str, enabled: bool, portable: bool) -> Result<()> {
    let hkey = open_run_key()?;
    let name = to_wide(value_name);
    // SAFETY: buffers outlive the calls; key closed afterwards.
    let status = unsafe {
        let s = if enabled {
            let args = if portable { " --portable" } else { "" };
            let cmd = to_wide(&format!("\"{}\"{args}", exe_path()));
            let bytes: Vec<u8> = cmd.iter().flat_map(|c| c.to_le_bytes()).collect();
            RegSetValueExW(hkey, PCWSTR(name.as_ptr()), None, REG_SZ, Some(&bytes))
        } else {
            let s = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
            // ERROR_FILE_NOT_FOUND is fine when already disabled.
            if s.0 == 2 { LSTATUS(0) } else { s }
        };
        let _ = RegCloseKey(hkey);
        s
    };
    if status.0 != 0 {
        return Err(win32_error(status.0 as u32));
    }
    Ok(())
}

/// The executable path currently registered for `value_name` (quotes stripped), if any.
pub fn registered_path(value_name: &str) -> Option<String> {
    registered_command(value_name).map(|command| command_path(&command).to_string())
}

/// The command line registered for `value_name`, if any.
fn registered_command(value_name: &str) -> Option<String> {
    let key = to_wide(RUN_KEY);
    let name = to_wide(value_name);
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: out-pointers reference locals with the declared sizes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.0 != 0 {
        return None;
    }
    let chars = (size as usize / 2).min(buf.len());
    let raw = from_wide(&buf[..chars]);
    Some(raw.trim_end_matches('\0').trim().to_string())
}

/// The program of a Run entry's command line: the quoted part, or the whole line unquoted.
fn command_path(command: &str) -> &str {
    match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => command,
    }
}

pub fn is_enabled(value_name: &str) -> bool {
    let key = to_wide(RUN_KEY);
    let name = to_wide(value_name);
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: out-pointers reference locals with the declared sizes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    status.0 == 0 && !from_wide(&buf).is_empty()
}

fn win32_error(code: u32) -> Error {
    // HRESULT_FROM_WIN32
    let hr = if code == 0 {
        0
    } else {
        (code & 0xffff) | 0x8007_0000
    };
    Error::from_hresult(windows_core::HRESULT(hr as i32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_executable_ignores_case_and_tolerates_missing_files() {
        let exe = std::env::current_exe().unwrap();
        let text = exe.to_string_lossy().to_string();
        assert!(same_executable(&text, &text.to_uppercase()));
        assert!(!same_executable(&text, r"C:\nowhere\pecofence.exe"));
        assert!(same_executable(
            r"C:\nowhere\PecoFence.exe",
            r"c:\NOWHERE\pecofence.exe"
        ));
    }
}
