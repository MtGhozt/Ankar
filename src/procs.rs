//! Which known agent CLI runs under a session's shell, from a Toolhelp32 process snapshot.

use crate::layout::Workspace;
use std::collections::HashSet;

/// (executable stem, launcher name shown for the session).
/// shortcut: matches the exe name only, so CLIs run through a node shim (`claude.cmd` ->
/// `node.exe`) are not recognised; read the process command line to cover them.
const KNOWN: &[(&str, &str)] = &[
    ("opencode", "opencode"),
    ("copilot", "copilot"),
    ("cursor-agent", "cursor-agent"),
    ("claude", "claude"),
    ("codex", "codex"),
    ("gemini", "gemini"),
    ("junie", "junie"),
    ("grok", "grok"),
    ("antigravity", "antigravity"),
];

pub struct ProcEntry {
    pub pid: u32,
    pub ppid: u32,
    /// File name, e.g. `opencode.exe`.
    pub exe: String,
}

#[cfg(windows)]
pub fn snapshot() -> Vec<ProcEntry> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    // SAFETY: plain Win32 calls; `entry` is initialised with its size as the API requires, and
    // the snapshot handle is closed on every path.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == -1isize as HANDLE {
            return out;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            out.push(ProcEntry {
                pid: entry.th32ProcessID,
                ppid: entry.th32ParentProcessID,
                exe: String::from_utf16_lossy(&entry.szExeFile[..len]),
            });
            ok = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
pub fn snapshot() -> Vec<ProcEntry> {
    Vec::new()
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn CreateJobObjectW(
        attrs: *const core::ffi::c_void,
        name: *const u16,
    ) -> windows_sys::Win32::Foundation::HANDLE;
}

#[cfg(windows)]
fn job_limit_flags() -> u32 {
    use windows_sys::Win32::System::JobObjects::{
        JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    // Silent breakaway would let OpenConsole leave the job; only explorer is marked breakaway.
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK
}

#[cfg(windows)]
fn explorer_creation_flags() -> u32 {
    windows_sys::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB
}

/// `explorer.exe` with `CREATE_BREAKAWAY_FROM_JOB`, so the window outlives Ankar.
pub fn explorer() -> std::process::Command {
    let mut cmd = std::process::Command::new("explorer.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(explorer_creation_flags());
    }
    cmd
}

#[cfg(windows)]
static CHILD_JOB: std::sync::atomic::AtomicPtr<core::ffi::c_void> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

/// Assign this process to a job before any PTY exists. Closing the job handle would kill Ankar.
#[cfg(windows)]
pub fn arm_child_job() {
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, JobObjectExtendedLimitInformation, SetInformationJobObject,
        JOBOBJECT_BASIC_LIMIT_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            log::warn!("job object: create failed ({})", std::io::Error::last_os_error());
            return;
        }
        let info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: job_limit_flags(),
                ..Default::default()
            },
            ..Default::default()
        };
        if SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
        {
            log::warn!("job object: limits not set ({})", std::io::Error::last_os_error());
            CloseHandle(job);
            return;
        }
        if AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
            log::warn!(
                "job object: already in a job that disallows nesting ({})",
                std::io::Error::last_os_error()
            );
            CloseHandle(job);
            return;
        }
        CHILD_JOB.store(job, Ordering::Relaxed);
    }
}

#[cfg(not(windows))]
pub fn arm_child_job() {}

/// Launcher name of the first known agent anywhere below `shell_pid`.
pub fn agent_under(shell_pid: u32, procs: &[ProcEntry]) -> Option<&'static str> {
    let mut seen = HashSet::from([shell_pid]);
    let mut queue = vec![shell_pid];
    while let Some(parent) = queue.pop() {
        for p in procs.iter().filter(|p| p.ppid == parent && p.pid != parent) {
            if !seen.insert(p.pid) {
                continue; // reused pids can make the "tree" loop
            }
            let lower = p.exe.to_ascii_lowercase();
            let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
            if let Some((_, name)) = KNOWN.iter().find(|(exe, _)| *exe == stem) {
                return Some(name);
            }
            queue.push(p.pid);
        }
    }
    None
}

/// Direct `OpenConsole.exe` children of this process (ConPTY console hosts).
pub fn openconsole_child_count(parent_pid: u32, procs: &[ProcEntry]) -> u32 {
    procs
        .iter()
        .filter(|p| p.ppid == parent_pid && p.exe.eq_ignore_ascii_case("OpenConsole.exe"))
        .count() as u32
}

/// One line in the ankar log: `mem <milestone>: N MB private`.
/// Debug builds only, and only when `ANKAR_MEMLOG=1`. Release builds do not include this.
#[cfg(debug_assertions)]
pub fn memlog(milestone: &str) {
    if std::env::var_os("ANKAR_MEMLOG").as_deref() != Some(std::ffi::OsStr::new("1")) {
        return;
    }
    match private_bytes_mb() {
        Some(mb) => log::info!("mem {milestone}: {mb} MB private"),
        None => log::info!("mem {milestone}: unavailable"),
    }
}

#[cfg(windows)]
pub fn private_bytes_mb() -> Option<u32> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: current-process handle; counters sized for EX so PrivateUsage is valid.
    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        if GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters as *mut PROCESS_MEMORY_COUNTERS_EX as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        ) == 0
        {
            return None;
        }
        Some((counters.PrivateUsage / (1024 * 1024)) as u32)
    }
}

#[cfg(not(windows))]
pub fn private_bytes_mb() -> Option<u32> {
    None
}

/// Console hosts ConPTY parks next to the shell; they are not work the user started.
const HOSTS: &[&str] = &["conhost.exe", "openconsole.exe"];

/// True while the shell runs a command (any child that is not a console host).
pub fn has_foreground_child(shell_pid: u32, procs: &[ProcEntry]) -> bool {
    procs.iter().any(|p| {
        p.ppid == shell_pid && p.pid != shell_pid && !HOSTS.contains(&p.exe.to_ascii_lowercase().as_str())
    })
}

/// One snapshot per probe. Every tab learns whether its shell runs a command (`busy_child`).
/// Plain-terminal tabs take the identity of the agent running inside them, and drop it again
/// when it exits; only the active tab is checked for that, launcher-started tabs never change.
pub fn probe(workspace: &mut Workspace) {
    let procs = snapshot();
    let active = workspace.active_tab;
    for (i, tab) in workspace.tabs.iter_mut().enumerate() {
        let pids: Vec<u32> = tab
            .sessions
            .values()
            .filter(|s| !s.is_exited())
            .filter_map(|s| s.shell_pid())
            .collect();
        tab.busy_child = pids.iter().any(|&pid| has_foreground_child(pid, &procs));
        if i != active || tab.command.is_some() {
            continue;
        }
        let found = pids.iter().find_map(|&pid| agent_under(pid, &procs));
        if tab.detected.as_deref() != found {
            tab.detected = found.map(str::to_owned);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, ppid: u32, exe: &str) -> ProcEntry {
        ProcEntry { pid, ppid, exe: exe.into() }
    }

    #[test]
    fn finds_a_known_agent_below_the_shell_and_only_there() {
        let procs = [
            p(1, 0, "explorer.exe"),
            p(10, 1, "pwsh.exe"),
            p(11, 10, "node.exe"),
            p(12, 11, "OpenCode.EXE"),
            p(20, 1, "pwsh.exe"),
            p(21, 20, "claude.exe"),
        ];
        assert_eq!(agent_under(10, &procs), Some("opencode"));
        assert_eq!(agent_under(20, &procs), Some("claude"));
        assert_eq!(agent_under(11, &procs), Some("opencode"));
        assert_eq!(agent_under(12, &procs), None, "the agent itself has no agent below it");
        assert_eq!(agent_under(1, &[p(2, 1, "git.exe")]), None);
    }

    #[test]
    fn a_shell_at_its_prompt_has_no_foreground_child() {
        let procs = [p(10, 1, "pwsh.exe"), p(11, 1, "conhost.exe"), p(12, 10, "OpenConsole.exe")];
        assert!(!has_foreground_child(10, &procs), "console hosts do not count");
        let busy = [p(10, 1, "pwsh.exe"), p(13, 10, "cargo.exe")];
        assert!(has_foreground_child(10, &busy));
        assert!(!has_foreground_child(13, &busy));
    }

    #[test]
    fn a_pid_loop_terminates() {
        let procs = [p(5, 6, "a.exe"), p(6, 5, "b.exe")];
        assert_eq!(agent_under(5, &procs), None);
    }

    #[test]
    fn the_live_snapshot_sees_this_process() {
        if cfg!(windows) {
            let me = std::process::id();
            assert!(snapshot().iter().any(|e| e.pid == me));
        }
    }

    #[cfg(windows)]
    #[test]
    fn job_limits_kill_on_close_and_explorer_breaks_away() {
        use windows_sys::Win32::System::JobObjects::{
            JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
        };
        use windows_sys::Win32::System::Threading::CREATE_BREAKAWAY_FROM_JOB;
        let flags = job_limit_flags();
        assert_eq!(flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE);
        assert_eq!(flags & JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_BREAKAWAY_OK);
        assert_eq!(flags & JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, 0);
        assert_eq!(explorer_creation_flags() & CREATE_BREAKAWAY_FROM_JOB, CREATE_BREAKAWAY_FROM_JOB);
    }
}
