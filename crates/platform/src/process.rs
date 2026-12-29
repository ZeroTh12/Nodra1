//! Process helpers: spawn a detached helper, wait for a process to exit.

use crate::bindings::*;
use crate::wide::to_wide;
use std::path::Path;
use windows_core::{Error, PCWSTR, PWSTR, Result};

const SYNCHRONIZE: u32 = 0x0010_0000;

/// Blocks until the process with `pid` exits. Returns immediately if it cannot be opened.
pub fn wait_for_process_exit(pid: u32) {
    // SAFETY: plain FFI calls; the handle is closed afterwards.
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, false, pid);
        if h.0.is_null() {
            return;
        }
        let _ = WaitForSingleObject(h, INFINITE);
        let _ = CloseHandle(h);
    }
}

/// Waits up to `timeout_ms` for the process with `pid` to exit. Returns `true` when it exited
/// within the wait (the watchdog's wait slice), `false` when the wait timed out and it runs on.
pub fn wait_for_exit_or(pid: u32, timeout_ms: u32) -> bool {
    // SAFETY: plain FFI calls; the handle is closed afterwards.
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, false, pid);
        if h.0.is_null() {
            return true; // cannot be opened: gone already
        }
        const WAIT_OBJECT_0: u32 = 0;
        let exited = WaitForSingleObject(h, timeout_ms) == WAIT_OBJECT_0;
        let _ = CloseHandle(h);
        exited
    }
}

/// Terminates the process at `pid` (a hung UI thread cannot be asked politely). Used by the
/// watchdog after the process stopped answering pings. Returns `false` when it could not be
/// opened or terminated.
pub fn terminate(pid: u32) -> bool {
    windows_core::link!("kernel32.dll" "system" fn TerminateProcess(hprocess: HANDLE, uexitcode: u32) -> windows_core::BOOL);
    const PROCESS_TERMINATE: u32 = 0x0001;
    // SAFETY: plain FFI calls; the handle is closed afterwards.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, false, pid);
        if h.0.is_null() {
            return false;
        }
        let killed = TerminateProcess(h, 1).as_bool();
        let _ = WaitForSingleObject(h, 5000);
        let _ = CloseHandle(h);
        killed
    }
}

pub fn current_pid() -> u32 {
    // SAFETY: plain FFI call.
    unsafe { GetCurrentProcessId() }
}

/// How this process wants to be scheduled at a given moment. Sign-in and the moment a user
/// touches a fence need CPU now; the rest of a session must not take any away from whatever
/// the user is actually working in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheduling {
    /// Sign-in and the first frames: ahead of the other startup apps (Run key, updaters, tray
    /// helpers) that are all still drawing at Normal priority.
    Startup,
    /// A fence is being dragged, scrolled, hovered or animated: normal priority for the length
    /// of the interaction. Not higher: the user is already looking at that fence, so it does
    /// not need to outrank their foreground window.
    Active,
    /// Idle: see [`idle`].
    Idle,
}

fn set_class(class: u32) -> bool {
    windows_core::link!("kernel32.dll" "system" fn SetPriorityClass(hprocess: HANDLE, dpriorityclass: u32) -> windows_core::BOOL);
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing.
    unsafe { SetPriorityClass(GetCurrentProcess(), class).as_bool() }
}

const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
const NORMAL_PRIORITY_CLASS: u32 = 0x0000_0020;
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// Applies `state` to this process. Returns whether the system accepted it (harmless to fail:
/// the process simply keeps the class it had).
///
/// `PROCESS_MODE_BACKGROUND_BEGIN` is deliberately *not* combined with an explicit class:
/// Windows cancels background mode the moment `SetPriorityClass` is called with anything else
/// (and lifting the CPU while background mode is on cannot be done through this API at all),
/// so a start that wants both would end up with neither. The three states are therefore:
///
/// * [`Scheduling::Startup`] — `ABOVE_NORMAL`, CPU only. The disk is left alone: a start reads
///   a handful of small files, and lowering its I/O priority would only delay the wallpaper it
///   is waiting for.
/// * [`Scheduling::Active`] — `NORMAL`, which also ends background mode.
/// * [`Scheduling::Idle`] — `BELOW_NORMAL_PRIORITY_CLASS` (0x4000). Below Normal, so the system
///   schedules this process only when nothing else wants the core; still above `IDLE`, so a
///   timer that must fire (a folder change, a wallpaper check) is not starved on a busy machine.
///
/// Background *mode* (`PROCESS_MODE_BACKGROUND_BEGIN`) would lower the CPU, I/O and memory
/// classes together, which is tempting for an idle organiser — but it replaces the class
/// instead of modifying it, and while it is on Windows refuses all three of the explicit
/// classes above (measured: the call reports success and the class still reads back Normal).
/// Having it would mean giving up the ability to take `NORMAL` for the half second a user is
/// actually dragging a fence, so the plain class is used and the I/O and memory sides are left
/// at the defaults Windows gives every other process.
pub fn set_scheduling(state: Scheduling) -> bool {
    match state {
        Scheduling::Startup => set_class(ABOVE_NORMAL_PRIORITY_CLASS),
        Scheduling::Active => set_class(NORMAL_PRIORITY_CLASS),
        Scheduling::Idle => set_class(BELOW_NORMAL_PRIORITY_CLASS),
    }
}

/// The scheduling class this process is actually in, so a caller (and the log) can tell whether
/// [`Scheduling::Idle`] really took effect.
pub fn scheduling_class() -> u32 {
    windows_core::link!("kernel32.dll" "system" fn GetPriorityClass(hprocess: HANDLE) -> u32);
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing.
    unsafe { GetPriorityClass(GetCurrentProcess()) }
}

/// The startup burst: CPU above Normal, so the fences draw before the user starts clicking
/// icons while Windows is still loading the rest of the tray. Paired with [`end_startup_burst`].
pub fn begin_startup_burst() -> bool {
    set_scheduling(Scheduling::Startup)
}

/// Ends the startup burst and settles to [`Scheduling::Idle`]: a fence that has been drawn does
/// not need the CPU, the disk or the page priority of an application the user is using.
pub fn end_startup_burst() -> bool {
    set_scheduling(Scheduling::Idle)
}

/// Raises this process's scheduling priority to Above Normal. Kept for callers that only want
/// the CPU half of the burst (see [`begin_startup_burst`]). Returns `false` when the system
/// refused (harmless; startup continues at the default class).
pub fn raise_priority_above_normal() -> bool {
    set_scheduling(Scheduling::Startup)
}

/// Lets any process take the foreground window from this one, e.g. the running instance that
/// a second launch asks to show its settings. Only works while this process may set it.
pub fn allow_foreground_handoff() {
    // SAFETY: plain FFI call; fails harmlessly without the foreground right.
    let _ =
        unsafe { crate::store_bindings::AllowSetForegroundWindow(crate::store_bindings::ASFW_ANY) };
}

/// How long ago the process at the server end of `pipe` (a connected client handle) started.
pub fn pipe_server_age(pipe: &std::fs::File) -> Option<std::time::Duration> {
    use std::os::windows::io::AsRawHandle;
    windows_core::link!("kernel32.dll" "system" fn GetNamedPipeServerProcessId(pipe: HANDLE, pid: *mut u32) -> windows_core::BOOL);
    windows_core::link!("kernel32.dll" "system" fn GetProcessTimes(process: HANDLE, created: *mut u64, exited: *mut u64, kernel: *mut u64, user: *mut u64) -> windows_core::BOOL);
    windows_core::link!("kernel32.dll" "system" fn GetSystemTimeAsFileTime(now: *mut u64));
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let (mut pid, mut created, mut now, mut unused) = (0u32, 0u64, 0u64, 0u64);
    // SAFETY: plain FFI calls on a live pipe handle; FILETIMEs are written as u64 (same layout);
    // the process handle is closed before returning.
    unsafe {
        GetNamedPipeServerProcessId(HANDLE(pipe.as_raw_handle()), &mut pid)
            .ok()
            .ok()?;
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if process.0.is_null() {
            return None;
        }
        let ok = GetProcessTimes(process, &mut created, &mut unused, &mut unused, &mut unused);
        let _ = CloseHandle(process);
        ok.ok().ok()?;
        GetSystemTimeAsFileTime(&mut now);
    }
    // FILETIME counts 100 ns intervals.
    Some(std::time::Duration::from_nanos(
        now.saturating_sub(created) * 100,
    ))
}

/// Whether process `pid` runs elevated (as administrator). `None` when its token cannot be
/// read, which for another user's or an elevated process is the usual answer.
pub fn is_elevated(pid: u32) -> Option<bool> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    // TOKEN_INFORMATION_CLASS::TokenElevation; the answer is a TOKEN_ELEVATION (one u32).
    const TOKEN_ELEVATION_CLASS: TOKEN_INFORMATION_CLASS = 20;
    // SAFETY: plain FFI calls; the process (unless it is the pseudo handle) and token handles
    // are closed before returning.
    unsafe {
        let own = pid == GetCurrentProcessId();
        let process = if own {
            GetCurrentProcess()
        } else {
            OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
        };
        if process.0.is_null() {
            return None;
        }
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(process, TOKEN_QUERY as u32, &mut token).as_bool();
        if !own {
            let _ = CloseHandle(process);
        }
        if !opened {
            return None;
        }
        let (mut elevated, mut len) = (0u32, 0u32);
        let ok = GetTokenInformation(
            token,
            TOKEN_ELEVATION_CLASS,
            Some((&mut elevated as *mut u32).cast()),
            4,
            &mut len,
        )
        .as_bool();
        let _ = CloseHandle(token);
        ok.then_some(elevated != 0)
    }
}

/// Seconds from the start of process `pid` to the start of this one (negative when `pid`
/// started later), e.g. how long after Explorer a launch at sign-in came.
pub fn seconds_after_start_of(pid: u32) -> Option<f64> {
    windows_core::link!("kernel32.dll" "system" fn GetProcessTimes(process: HANDLE, created: *mut u64, exited: *mut u64, kernel: *mut u64, user: *mut u64) -> windows_core::BOOL);
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    // SAFETY: FILETIMEs are written as u64 (same layout) into locals.
    let created = |process: HANDLE| unsafe {
        let (mut created, mut unused) = (0u64, 0u64);
        GetProcessTimes(process, &mut created, &mut unused, &mut unused, &mut unused)
            .as_bool()
            .then_some(created)
    };
    // SAFETY: plain FFI calls; the opened process handle is closed before returning.
    let theirs = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid);
        if process.0.is_null() {
            return None;
        }
        let at = created(process);
        let _ = CloseHandle(process);
        at?
    };
    // SAFETY: GetCurrentProcess is a pseudo handle that needs no closing.
    let ours = created(unsafe { GetCurrentProcess() })?;
    // FILETIME counts 100 ns intervals.
    Some((ours as f64 - theirs as f64) / 10_000_000.0)
}

/// True when running from an MSIX package (Microsoft Store install). Packaged processes
/// get virtualized HKCU writes, so the Run-key autostart is replaced by the manifest's
/// `windows.startupTask`, which users control under Settings > Apps > Startup.
pub fn is_packaged() -> bool {
    const APPMODEL_ERROR_NO_PACKAGE: i32 = 15700;
    windows_core::link!("kernel32.dll" "system" fn GetCurrentPackageFullName(length: *mut u32, name: windows_core::PWSTR) -> i32);
    let mut len = 0u32;
    // SAFETY: querying the required length only; a null buffer is documented as valid.
    let status = unsafe { GetCurrentPackageFullName(&mut len, PWSTR::null()) };
    status != APPMODEL_ERROR_NO_PACKAGE
}

/// Asks Windows to start this program again (without arguments) after it closed for an update:
/// a Store package update or an installer using Restart Manager. Not after a crash, a hang or
/// a reboot, where the watchdog and the startup entry take care of it.
pub fn register_restart_after_update() -> Result<()> {
    const RESTART_NO_CRASH: u32 = 1;
    const RESTART_NO_HANG: u32 = 2;
    const RESTART_NO_REBOOT: u32 = 8;
    windows_core::link!("kernel32.dll" "system" fn RegisterApplicationRestart(pwzcommandline: PCWSTR, dwflags: u32) -> windows_core::HRESULT);
    // SAFETY: a null command line is documented as valid (restart without arguments).
    unsafe {
        RegisterApplicationRestart(
            PCWSTR::null(),
            RESTART_NO_CRASH | RESTART_NO_HANG | RESTART_NO_REBOOT,
        )
    }
    .ok()
}

/// Starts `exe` with `args` as a detached process (no console window). Returns its pid.
pub fn spawn_detached(exe: &str, args: &[&str]) -> Result<u32> {
    let mut cmd = format!("\"{exe}\"");
    for a in args {
        cmd.push(' ');
        cmd.push('"');
        cmd.push_str(a);
        cmd.push('"');
    }
    let mut cmd_w = to_wide(&cmd);
    let exe_w = to_wide(exe);
    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();
    // SAFETY: buffers outlive the call; handles are closed afterwards.
    unsafe {
        let ok = CreateProcessW(
            PCWSTR(exe_w.as_ptr()),
            Some(PWSTR(cmd_w.as_mut_ptr())),
            None,
            None,
            false,
            CREATE_NO_WINDOW as u32,
            None,
            PCWSTR::null(),
            &si,
            &mut pi,
        );
        if !ok.as_bool() {
            return Err(Error::from_thread());
        }
        let _ = CloseHandle(pi.hThread);
        let _ = CloseHandle(pi.hProcess);
        Ok(pi.dwProcessId)
    }
}

/// Runs a command and waits for it, returning its exit code and the bytes it wrote to stdout.
///
/// Used for the few external system tools whose *result* we need (`schtasks` for the startup
/// task): `spawn_detached` is fire-and-forget and cannot report whether an update worked. No
/// shell is involved — the executable is launched directly — so arguments with spaces or non-
/// ASCII text (a Chinese install path) need no quoting discipline beyond the array itself.
pub fn run_and_wait(exe: &Path, args: &[&str]) -> std::io::Result<(i32, Vec<u8>)> {
    let (code, out, _) = run_and_wait_verbose(exe, args)?;
    Ok((code, out))
}

/// Same, with stderr kept: `schtasks` reports why it refused on stderr, and dropping it left the
/// startup-task log with a bare `E_FAIL` and no reason (the field had a blank `output=` next to
/// it for months). Also keeps the spawn failure distinguishable from a non-zero exit.
pub fn run_and_wait_verbose(exe: &Path, args: &[&str]) -> std::io::Result<(i32, Vec<u8>, Vec<u8>)> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = std::process::Command::new(exe)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    let code = output.status.code().unwrap_or(-1);
    Ok((code, output.stdout, output.stderr))
}
