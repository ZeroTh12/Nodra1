//! Logon-time startup through Task Scheduler instead of the Run key.
//!
//! `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` is not the fast path it looks like:
//! Windows serialises Run entries after sign-in has finished, and measured sessions start them
//! many seconds after Explorer (this app logged `after_explorer_s=9.9`). Task Scheduler's logon
//! trigger runs in the sign-in path itself, which is what makes a desktop utility appear before
//! the user notices their icons. The Run key stays as the fallback: if the task is missing,
//! disabled, or its registration failed, startup still works the old way.
//!
//! Registration goes through `schtasks.exe` rather than the `ITaskService` COM API: the COM
//! surface needs a generated bindings file, and the task's shape here is fixed and tiny. The
//! command line is built as an argument array — never a shell string — so an install path with
//! spaces or Chinese characters (this project's own build path) needs no escaping.

use crate::process;
use std::path::{Path, PathBuf};

/// Value name and task name both use the product name, so an upgrade in place replaces rather
/// than duplicates the entry.
const TASK_NAME: &str = "PecoFence";

/// `schtasks` exit code for "no such task".
const SCHED_E_NOT_FOUND: i32 = 1;

fn schtasks_exe() -> PathBuf {
    let windir = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    windir.join("System32").join("schtasks.exe")
}

/// The command `schtasks /Create` needs, as an argument array.
///
/// `/RL LIMITED` keeps the task out of elevation: the app must run at the user's own integrity
/// level, because it manipulates that user's desktop and must not be a privileged process
/// (elevated fences cannot sit under Explorer's windows anyway — the app already detects that).
/// `/F` makes the call idempotent, which is what lets an upgrade overwrite the task.
fn create_args(exe: &str, portable: bool) -> Vec<String> {
    let command = if portable {
        format!("\"{exe}\" --portable")
    } else {
        format!("\"{exe}\"")
    };
    vec![
        "/Create".into(),
        "/TN".into(),
        TASK_NAME.into(),
        // `/TR` takes one command line; schtasks parses it like a shell would, so the
        // executable must be quoted as a whole.
        "/TR".into(),
        command,
        "/SC".into(),
        "ONLOGON".into(),
        "/RL".into(),
        "LIMITED".into(),
        // Startup must not wait for an idle machine or a network. The format is `mmmm:ss`
        // (minutes:seconds), *not* ISO 8601: `PT0S` made `schtasks` reject the whole task with
        // E_FAIL, which silently sent every install back to the Run key and cost the user the
        // ~10 s between sign-in finishing and the fences appearing. Measured on this machine:
        // `C:/Windows/System32/Tasks/PecoFence` never existed while the log said
        // "registration refused". Do not "tidy" this back into a duration string.
        "/DELAY".into(),
        "0000:00".into(),
        "/F".into(),
    ]
}

/// Owned argument slices for [`process::run_and_wait`].
fn as_refs(args: &[String]) -> Vec<&str> {
    args.iter().map(String::as_str).collect()
}

/// Whether a startup task named like this product exists (enabled or not).
pub fn task_exists() -> bool {
    let code = run(&["/Query", "/TN", TASK_NAME]);
    // `schtasks` answers 0 for an existing task; anything else means it is absent, disabled by
    // policy, or unreadable. All of those are "not usable", which is all the caller needs.
    code == 0
}

fn run(args: &[&str]) -> i32 {
    match process::run_and_wait(&schtasks_exe(), args) {
        Ok((code, _)) => code,
        Err(e) => {
            // The spawn itself failed: a policy, an antivirus, or a missing file. Distinct from
            // a non-zero exit, which means schtasks ran and said no.
            tracing::warn!(error = %e, exe = %schtasks_exe().display(), "schtasks could not be run");
            SCHED_E_NOT_FOUND
        }
    }
}

/// Registers (or replaces) the logon task for `exe`. Returns whether it now exists.
pub fn install(exe: &Path, portable: bool) -> bool {
    let args = create_args(&exe.to_string_lossy(), portable);
    let refs = as_refs(&args);
    match process::run_and_wait_verbose(&schtasks_exe(), &refs) {
        Ok((0, _, _)) => {
            tracing::info!(portable, "startup task registered");
            true
        }
        Ok((code, out, err)) => {
            // A locked-down machine may refuse task creation (group policy); the Run key still
            // covers startup, so this is a degraded path, not a failure to report loudly. Both
            // streams are logged: refusing is the one failure that decides whether the app
            // starts at sign-in or several seconds after Explorer, so the reason has to be
            // readable in the log without a debugger.
            tracing::warn!(
                code,
                stdout = %String::from_utf8_lossy(&out).trim(),
                stderr = %String::from_utf8_lossy(&err).trim(),
                "startup task registration refused; falling back to the Run key"
            );
            false
        }
        Err(e) => {
            tracing::warn!(error = %e, "startup task registration failed to run");
            false
        }
    }
}

/// Removes the startup task. Missing is success.
pub fn uninstall() -> bool {
    let code = run(&["/Delete", "/TN", TASK_NAME, "/F"]);
    // 0 = deleted; 1 = was not there. Both leave the machine without the task.
    if code != 0 && code != SCHED_E_NOT_FOUND {
        tracing::warn!(code, "startup task could not be deleted");
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_args_quote_the_executable_and_keep_a_low_integrity_level() {
        let args = create_args(r"D:\项目库\Nodra\pecofence.exe", false);
        let joined = args.join(" ");
        // The path is quoted as a whole, so spaces and non-ASCII survive schtasks' parser.
        assert!(joined.contains("/TR \"D:\\项目库\\Nodra\\pecofence.exe\""));
        // No `--portable` for an installed copy.
        assert!(!joined.contains("--portable"));
        // A startup helper must never be elevated: it draws under the user's own desktop.
        assert!(joined.contains("/RL LIMITED"));
        // Idempotent, and no artificial delay — in the format `schtasks` actually accepts.
        assert!(joined.contains("/F"));
        assert!(joined.contains("/DELAY 0000:00"));
        // `PT0S` (ISO 8601) is rejected by schtasks and silently disables the whole fast path.
        assert!(!joined.contains("PT0S"));
    }

    #[test]
    fn portable_copy_starts_with_its_own_configuration() {
        let args = create_args(r"C:\Tools\pecofence.exe", true);
        let joined = args.join(" ");
        assert!(joined.contains("/TR \"C:\\Tools\\pecofence.exe\" --portable"));
    }

    #[test]
    fn task_name_matches_the_application() {
        // The install/upgrade path replaces by name; a rename here would leave the old task
        // behind and start the app twice at logon.
        assert_eq!(TASK_NAME, pecofence_core::brand::NAME);
    }
}
