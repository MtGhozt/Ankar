//! Which known agent CLI runs under a session's shell, from a Toolhelp32 process snapshot.

use crate::layout::Workspace;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// (executable stem, launcher name shown for the session).
/// The walk goes through shims: Copilot is `copilot.cmd` -> `node.exe` -> native `copilot.exe`,
/// Junie is `junie.bat` -> `cmd.exe` -> `junie.exe` (JVM in-process), so a bare `node.exe` never matches.
/// shortcut: matches the exe name only, so a CLI that stays pure node (`claude.cmd` ->
/// `node.exe`) is not recognised; read the process command line to cover it.
const KNOWN: &[(&str, &str)] = &[
    ("opencode", "opencode"),
    ("copilot", "Copilot"),
    ("cursor-agent", "cursor-agent"),
    ("claude", "claude"),
    ("codex", "codex"),
    ("gemini", "gemini"),
    ("junie", "Junie"),
    ("grok", "grok"),
    ("antigravity", "antigravity"),
    ("agy", "antigravity"),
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
    fn CreateIoCompletionPort(
        file: windows_sys::Win32::Foundation::HANDLE,
        existing: windows_sys::Win32::Foundation::HANDLE,
        key: usize,
        threads: u32,
    ) -> windows_sys::Win32::Foundation::HANDLE;
    fn GetQueuedCompletionStatus(
        port: windows_sys::Win32::Foundation::HANDLE,
        bytes: *mut u32,
        key: *mut usize,
        overlapped: *mut *mut core::ffi::c_void,
        millis: u32,
    ) -> i32;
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

/// Launcher name and PID of the first known agent anywhere below `shell_pid`.
pub fn agent_pid_under(shell_pid: u32, procs: &[ProcEntry]) -> Option<(&'static str, u32)> {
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
                return Some((name, p.pid));
            }
            queue.push(p.pid);
        }
    }
    None
}

/// Launcher name of the first known agent anywhere below `shell_pid`.
pub fn agent_under(shell_pid: u32, procs: &[ProcEntry]) -> Option<&'static str> {
    agent_pid_under(shell_pid, procs).map(|(name, _)| name)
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
    foreground_child_exe(shell_pid, procs).is_some()
}

/// Exe name of the first foreground child directly under `shell_pid` (excluding console hosts).
pub fn foreground_child_exe(shell_pid: u32, procs: &[ProcEntry]) -> Option<String> {
    procs
        .iter()
        .find(|p| {
            p.ppid == shell_pid
                && p.pid != shell_pid
                && !HOSTS.contains(&p.exe.to_ascii_lowercase().as_str())
        })
        .map(|p| p.exe.clone())
}

#[derive(Clone, Default, PartialEq, Eq)]
struct Interest {
    shells: Vec<u32>,
    /// Shell pids of the active plain tab (agent name detection).
    agents: Vec<u32>,
}

static INTEREST: Mutex<Interest> = Mutex::new(Interest { shells: Vec::new(), agents: Vec::new() });
static DIRTY: AtomicBool = AtomicBool::new(false);
static WATCHER: AtomicBool = AtomicBool::new(false);
/// Pids Ankar itself spawned (git, OpenConsole). Their start/exit is not a shell child.
static HELPERS: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Pids the once-a-second worker compares. The UI thread publishes; the worker never touches `Workspace`.
pub fn publish_interest(workspace: &Workspace) {
    let mut shells = Vec::new();
    let mut agents = Vec::new();
    for tab in &workspace.tabs {
        for session in tab.sessions.values() {
            if session.is_exited() {
                continue;
            }
            let Some(pid) = session.shell_pid() else { continue };
            shells.push(pid);
            agents.push(pid);
        }
    }
    shells.sort_unstable();
    shells.dedup();
    agents.sort_unstable();
    agents.dedup();
    let next = Interest { shells, agents };
    if let Ok(mut slot) = INTEREST.lock() {
        if *slot != next {
            *slot = next;
        }
    }
}

/// Watches shell children. Wakes the UI only when a child or detected agent changed.
/// A full Toolhelp snapshot is about 10 ms, so the idle wait is a job completion port
/// (process start/exit). The 1 s poll runs only when that port could not be armed.
pub fn ensure_watcher(ctx: &egui::Context) {
    if WATCHER.load(Ordering::Acquire) || WATCHER.swap(true, Ordering::AcqRel) {
        return;
    }
    let ctx = ctx.clone();
    let spawned = std::thread::Builder::new().name("ankar-procs".into()).spawn(move || {
        let mut last = String::new();
        note_if_changed(&ctx, &mut last);
        #[cfg(windows)]
        if let Some(port) = job_completion_port() {
            log::info!("process watch: job port");
            loop {
                match wait_job(port) {
                    JobWait::Process(pid) => {
                        if !helper_process(pid) {
                            note_if_changed(&ctx, &mut last);
                        }
                    }
                    JobWait::Other => {}
                    JobWait::Dead => {
                        log::warn!(
                            "process watch: completion port wait failed ({})",
                            std::io::Error::last_os_error()
                        );
                        break;
                    }
                }
            }
        } else {
            log::info!("process watch: 1s poll");
        }
        #[cfg(not(windows))]
        log::info!("process watch: 1s poll");
        loop {
            std::thread::sleep(Duration::from_secs(1));
            if crate::window_watch::is_minimized() {
                continue;
            }
            note_if_changed(&ctx, &mut last);
        }
    });
    if spawned.is_err() {
        WATCHER.store(false, Ordering::Release);
    }
}

fn note_if_changed(ctx: &egui::Context, last: &mut String) {
    let interest = INTEREST.lock().map(|g| g.clone()).unwrap_or_default();
    let fp = if interest.shells.is_empty() {
        String::new()
    } else {
        fingerprint(&interest, &snapshot())
    };
    if fp != *last {
        *last = fp;
        DIRTY.store(true, Ordering::Release);
        crate::window_watch::wake(ctx);
    }
}

#[cfg(windows)]
enum JobWait {
    Process(u32),
    Other,
    Dead,
}

/// `NEW_PROCESS` / `EXIT_PROCESS` / `ABNORMAL_EXIT_PROCESS`. Not exported by windows-sys 0.61.
#[cfg(windows)]
const JOB_PROCESS_EVENT: &[u32] = &[6, 7, 8];

#[cfg(windows)]
fn job_completion_port() -> Option<windows_sys::Win32::Foundation::HANDLE> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        SetInformationJobObject, JOBOBJECT_ASSOCIATE_COMPLETION_PORT, JobObjectAssociateCompletionPortInformation,
    };
    let job = CHILD_JOB.load(Ordering::Relaxed);
    if job.is_null() {
        return None;
    }
    // SAFETY: a new completion port, then one SetInformationJobObject on the job we created.
    // The port stays open for the process lifetime.
    unsafe {
        let invalid = -1isize as windows_sys::Win32::Foundation::HANDLE;
        let port = CreateIoCompletionPort(invalid, std::ptr::null_mut(), 0, 1);
        if port.is_null() || port == invalid {
            return None;
        }
        let info = JOBOBJECT_ASSOCIATE_COMPLETION_PORT {
            CompletionKey: std::ptr::null_mut(),
            CompletionPort: port,
        };
        if SetInformationJobObject(
            job,
            JobObjectAssociateCompletionPortInformation,
            &info as *const JOBOBJECT_ASSOCIATE_COMPLETION_PORT as *const core::ffi::c_void,
            std::mem::size_of::<JOBOBJECT_ASSOCIATE_COMPLETION_PORT>() as u32,
        ) == 0
        {
            CloseHandle(port);
            return None;
        }
        Some(port)
    }
}

#[cfg(windows)]
fn wait_job(port: windows_sys::Win32::Foundation::HANDLE) -> JobWait {
    let mut bytes = 0u32;
    let mut key = 0usize;
    let mut overlapped = std::ptr::null_mut();
    // SAFETY: `port` is the completion port from `job_completion_port`. The job posts the
    // message id in `bytes` and the pid in `overlapped`; neither is a real pointer we dereference.
    let ok = unsafe { GetQueuedCompletionStatus(port, &mut bytes, &mut key, &mut overlapped, u32::MAX) };
    let _ = key;
    if ok == 0 {
        return JobWait::Dead;
    }
    if JOB_PROCESS_EVENT.contains(&bytes) {
        JobWait::Process(overlapped as usize as u32)
    } else {
        JobWait::Other
    }
}

/// True for a process Ankar spawned (our `git`, OpenConsole). One OpenProcess, not a full snapshot.
#[cfg(windows)]
fn helper_process(pid: u32) -> bool {
    match parent_pid(pid) {
        Some(parent) if parent == std::process::id() => {
            let _ = HELPERS.lock().map(|mut set| {
                if !set.contains(&pid) {
                    set.push(pid);
                }
            });
            true
        }
        Some(_) => false,
        None => HELPERS.lock().map(|mut set| {
            let before = set.len();
            set.retain(|id| *id != pid);
            set.len() != before
        }).unwrap_or(false),
    }
}

#[cfg(windows)]
fn parent_pid(pid: u32) -> Option<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::OpenProcess;
    const QUERY: u32 = 0x1000; // PROCESS_QUERY_LIMITED_INFORMATION
    #[repr(C)]
    struct Basic {
        reserved1: *mut core::ffi::c_void,
        peb: *mut core::ffi::c_void,
        reserved2: [*mut core::ffi::c_void; 2],
        pid: usize,
        parent: usize,
    }
    #[link(name = "ntdll")]
    extern "system" {
        fn NtQueryInformationProcess(
            process: windows_sys::Win32::Foundation::HANDLE,
            class: u32,
            info: *mut Basic,
            len: u32,
            ret: *mut u32,
        ) -> i32;
    }
    // SAFETY: query-only handle, closed on every path. We only read `parent`.
    unsafe {
        let handle = OpenProcess(QUERY, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut info = Basic {
            reserved1: std::ptr::null_mut(),
            peb: std::ptr::null_mut(),
            reserved2: [std::ptr::null_mut(); 2],
            pid: 0,
            parent: 0,
        };
        let mut len = 0u32;
        let status = NtQueryInformationProcess(
            handle,
            0,
            &mut info,
            std::mem::size_of::<Basic>() as u32,
            &mut len,
        );
        CloseHandle(handle);
        if status != 0 {
            return None;
        }
        Some(info.parent as u32)
    }
}

pub fn take_dirty() -> bool {
    DIRTY.swap(false, Ordering::AcqRel)
}

fn fingerprint(interest: &Interest, procs: &[ProcEntry]) -> String {
    let mut fp = String::new();
    for pid in &interest.shells {
        fp.push(if has_foreground_child(*pid, procs) { '1' } else { '0' });
    }
    fp.push(';');
    for pid in &interest.agents {
        if let Some((name, agent_pid)) = agent_pid_under(*pid, procs) {
            fp.push_str(name);
            fp.push(':');
            fp.push_str(&agent_pid.to_string());
        }
        fp.push(',');
    }
    fp
}

/// All live descendant PIDs below `shell_pid` (excluding console hosts).
pub fn subtree_pids_under(shell_pid: u32, procs: &[ProcEntry]) -> Vec<u32> {
    let mut out = Vec::new();
    let mut stack = vec![shell_pid];
    while let Some(parent) = stack.pop() {
        for p in procs {
            if p.ppid == parent
                && p.pid != parent
                && !out.contains(&p.pid)
                && !HOSTS.contains(&p.exe.to_ascii_lowercase().as_str())
            {
                out.push(p.pid);
                stack.push(p.pid);
            }
        }
    }
    out
}

/// Process creation time in Unix epoch milliseconds (Windows only).
#[cfg(windows)]
pub fn process_start_ms(pid: u32) -> Option<i64> {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    const WINDOWS_TO_UNIX_EPOCH_100NS: i64 = 116_444_736_000_000_000;
    // SAFETY: query-only handle closed immediately after GetProcessTimes.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let ok = GetProcessTimes(handle, &mut creation, &mut exit, &mut kernel, &mut user);
        CloseHandle(handle);
        if ok == 0 {
            return None;
        }
        let ticks = ((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64);
        let unix_100ns = (ticks as i64).checked_sub(WINDOWS_TO_UNIX_EPOCH_100NS)?;
        Some(unix_100ns / 10_000)
    }
}

#[cfg(not(windows))]
pub fn process_start_ms(_pid: u32) -> Option<i64> {
    None
}

/// One snapshot per probe. Every tab learns whether its shell runs a command (`busy_child`).
/// A known agent under the shell sets `detected`. Clearing that name when the child exits
/// happens in `status` (`agent_child_left`), including launcher tabs.
pub fn probe(workspace: &mut Workspace) {
    let procs = snapshot();
    for tab in workspace.tabs.iter_mut() {
        let is_wsl_tab = tab.profile_id == "wsl" || tab.profile_id.starts_with("wsl:");
        let mut pids = Vec::new();
        let mut focused_changed = false;
        let pane_count = tab.sessions.len();
        for (&pane_id, session) in tab.sessions.iter() {
            if session.is_exited() {
                continue;
            }
            let Some(pid) = session.shell_pid() else { continue };
            pids.push(pid);
            if !is_wsl_tab && !crate::shell::is_wsl_program(session.program()) {
                let agent = agent_pid_under(pid, &procs);
                let subtree = subtree_pids_under(pid, &procs);
                let changed = session.sync_agent_process(agent, process_start_ms, subtree);
                if changed && (pane_id == tab.focused_pane || pane_count == 1) {
                    focused_changed = true;
                }
            }
        }
        if focused_changed {
            tab.resumed_session_id = None;
            tab.session_title = None;
        }
        tab.busy_child = pids.iter().any(|&pid| has_foreground_child(pid, &procs));
        if tab.command.is_some() {
            continue;
        }
        if let Some(found) = pids.iter().find_map(|&pid| agent_under(pid, &procs)) {
            if tab.detected.as_deref() != Some(found) {
                tab.detected = Some(found.to_owned());
            }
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
    fn junie_and_copilot_are_found_through_their_shims_but_plain_node_is_not() {
        let procs = [
            p(10, 1, "pwsh.exe"),
            p(11, 10, "cmd.exe"),
            p(12, 11, "junie.exe"),
            p(20, 1, "pwsh.exe"),
            p(21, 20, "copilot.exe"),
            p(22, 21, "cmd.exe"),
            p(23, 22, "node.exe"),
            p(24, 23, "copilot.exe"),
            p(30, 1, "pwsh.exe"),
            p(31, 30, "node.exe"),
            p(32, 31, "esbuild.exe"),
        ];
        assert_eq!(agent_under(10, &procs), Some("Junie"));
        assert_eq!(agent_under(20, &procs), Some("Copilot"));
        assert_eq!(agent_under(22, &procs), Some("Copilot"), "npm shim: node.exe -> copilot.exe");
        assert_eq!(agent_under(30, &procs), None, "a plain node script is not an agent");
    }

    #[test]
    fn agy_under_a_shell_is_antigravity() {
        let procs = [p(10, 1, "pwsh.exe"), p(11, 10, "agy.exe")];
        assert_eq!(agent_under(10, &procs), Some("antigravity"));
        assert_eq!(agent_pid_under(10, &procs), Some(("antigravity", 11)));
    }

    #[test]
    fn fingerprint_changes_when_agent_pid_changes_for_same_name() {
        let interest = Interest { shells: vec![10], agents: vec![10] };
        let fp1 = fingerprint(&interest, &[p(10, 1, "pwsh.exe"), p(11, 10, "agy.exe")]);
        let fp2 = fingerprint(&interest, &[p(10, 1, "pwsh.exe"), p(12, 10, "agy.exe")]);
        assert_ne!(fp1, fp2);
    }

    #[test]
    fn a_shell_at_its_prompt_has_no_foreground_child() {
        let procs = [p(10, 1, "pwsh.exe"), p(11, 1, "conhost.exe"), p(12, 10, "OpenConsole.exe")];
        assert!(!has_foreground_child(10, &procs), "console hosts do not count");
        assert_eq!(foreground_child_exe(10, &procs), None);
        let busy = [p(10, 1, "pwsh.exe"), p(12, 10, "OpenConsole.exe"), p(13, 10, "cargo.exe")];
        assert!(has_foreground_child(10, &busy));
        assert_eq!(foreground_child_exe(10, &busy).as_deref(), Some("cargo.exe"));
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
