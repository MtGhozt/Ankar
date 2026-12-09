//! One background thread per open git root. `ReadDirectoryChangesW` on the work tree and on
//! `.git` (a worktree's git dir may live outside the tree). Object, `target/`, and
//! `node_modules/` events do not refresh. A focused 60 s poll covers a missed notification.
//! `FindFirstChangeNotificationW` is not used: it does not name the path, so those directories
//! could not be ignored.

use crate::gitinfo::{self, FileChange};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const DEBOUNCE: Duration = Duration::from_millis(300);
const SAFETY: Duration = Duration::from_secs(60);

/// What the last git refresh saw for the active tab's repo.
#[derive(Clone, Default)]
pub struct GitSnapshot {
    pub root: Option<PathBuf>,
    pub branch: Option<String>,
    pub changes: Option<Arc<Vec<FileChange>>>,
    /// Bumped whenever branch or changes differ from the previous refresh.
    pub generation: u64,
}

impl GitSnapshot {
    pub fn totals(&self) -> Option<(usize, u32, u32)> {
        self.changes.as_deref().map(|c| gitinfo::totals(c))
    }
}

struct RepoSlot {
    stop: Arc<AtomicBool>,
    poke: Arc<AtomicBool>,
    wake: isize,
    thread: Option<std::thread::JoinHandle<()>>,
    snap: GitSnapshot,
}

#[derive(Default)]
struct WatchState {
    active_root: Option<PathBuf>,
    shown: GitSnapshot,
    focused: bool,
    repos: HashMap<PathBuf, RepoSlot>,
}

/// Shared git watcher: one `ankar-git` thread per repo root.
#[derive(Default)]
pub struct GitWatch {
    state: Arc<Mutex<WatchState>>,
}

impl Drop for GitWatch {
    fn drop(&mut self) {
        let repos = {
            let Ok(mut guard) = self.state.lock() else { return };
            for slot in guard.repos.values() {
                slot.stop.store(true, Ordering::Relaxed);
            }
            std::mem::take(&mut guard.repos)
        };
        for (_, slot) in repos {
            signal_event(slot.wake);
            if let Some(thread) = slot.thread {
                let _ = thread.join();
            }
            close_handle(slot.wake);
        }
    }
}

impl GitWatch {
    /// `active` is the foreground tab's project key. `open` is every tab (one watcher per root;
    /// the thread stops when the last tab for that root is gone).
    pub fn refresh(&self, ctx: &egui::Context, active: Option<&str>, open: &[String]) {
        let focused = crate::window_watch::is_focused() && !crate::window_watch::is_minimized();
        let mut wanted: HashSet<PathBuf> = open.iter().filter_map(|key| repo_root(key)).collect();
        if let Some(root) = active.and_then(repo_root) {
            wanted.insert(root);
        }
        let mut signal = Vec::new();
        let mut start = Vec::new();
        {
            let Ok(mut guard) = self.state.lock() else { return };
            let rising = focused && !guard.focused;
            guard.focused = focused;
            let new_root = active.and_then(repo_root);
            if guard.active_root != new_root {
                show_root(&mut guard, new_root);
            }
            reap(&mut guard.repos);
            for root in &wanted {
                if !guard.repos.contains_key(root) {
                    start.push(root.clone());
                }
            }
            for (root, slot) in &guard.repos {
                if !wanted.contains(root) {
                    slot.stop.store(true, Ordering::Relaxed);
                    signal.push(slot.wake);
                } else if rising {
                    signal.push(slot.wake);
                }
            }
        }
        for wake in signal {
            signal_event(wake);
        }
        for root in start {
            self.spawn(ctx, root);
        }
    }

    pub fn snapshot(&self) -> GitSnapshot {
        self.state.lock().map(|guard| guard.shown.clone()).unwrap_or_default()
    }

    /// Runs git now on the active repo (after a commit, revert, discard, or branch switch).
    pub fn invalidate(&self) {
        let Ok(guard) = self.state.lock() else { return };
        let Some(root) = guard.active_root.clone() else { return };
        let Some(slot) = guard.repos.get(&root) else { return };
        slot.poke.store(true, Ordering::Release);
        signal_event(slot.wake);
    }

    fn spawn(&self, ctx: &egui::Context, root: PathBuf) {
        let Some(wake) = create_event() else { return };
        let stop = Arc::new(AtomicBool::new(false));
        let poke = Arc::new(AtomicBool::new(true));
        let state = self.state.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new().name("ankar-git".into()).spawn({
            let root = root.clone();
            let stop = stop.clone();
            let poke = poke.clone();
            move || watch_repo(root, stop, poke, wake, state, ctx)
        });
        let Ok(mut guard) = self.state.lock() else {
            close_handle(wake);
            return;
        };
        match spawned {
            Ok(thread) => {
                let snap_root = root.clone();
                guard.repos.insert(
                    root,
                    RepoSlot {
                        stop,
                        poke,
                        wake,
                        thread: Some(thread),
                        snap: GitSnapshot { root: Some(snap_root), ..GitSnapshot::default() },
                    },
                );
            }
            Err(_) => close_handle(wake),
        }
    }
}

fn show_root(guard: &mut WatchState, new_root: Option<PathBuf>) {
    guard.shown.generation = guard.shown.generation.saturating_add(1);
    guard.shown.branch = None;
    guard.shown.changes = None;
    guard.shown.root = new_root.clone();
    if let Some(root) = &new_root {
        if let Some(slot) = guard.repos.get(root) {
            guard.shown.branch = slot.snap.branch.clone();
            guard.shown.changes = slot.snap.changes.clone();
        }
    }
    guard.active_root = new_root;
}

fn reap(repos: &mut HashMap<PathBuf, RepoSlot>) {
    repos.retain(|_, slot| {
        let dead = slot.stop.load(Ordering::Relaxed) && slot.thread.as_ref().is_some_and(|thread| thread.is_finished());
        if !dead {
            return true;
        }
        if let Some(thread) = slot.thread.take() {
            let _ = thread.join();
        }
        close_handle(slot.wake);
        slot.wake = 0;
        false
    });
}

fn repo_root(key: &str) -> Option<PathBuf> {
    let path = PathBuf::from(key);
    path.join(".git").exists().then_some(path)
}

pub(crate) fn event_ignored(rel: &str) -> bool {
    let slash = rel.replace('\\', "/");
    let parts: Vec<&str> = slash.split('/').filter(|part| !part.is_empty() && *part != ".").collect();
    if parts.len() >= 2 && parts[0] == ".git" && parts[1] == "objects" {
        return true;
    }
    parts.iter().any(|part| *part == "target" || *part == "node_modules")
}

pub(crate) fn notify_bytes(buf: &[u8], prefix: &str) -> bool {
    let mut off = 0usize;
    while off + 12 <= buf.len() {
        let next = u32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]) as usize;
        let len = u32::from_le_bytes([buf[off + 8], buf[off + 9], buf[off + 10], buf[off + 11]]) as usize;
        let start = off + 12;
        if !len.is_multiple_of(2) || start + len > buf.len() {
            return true;
        }
        let mut units = Vec::with_capacity(len / 2);
        for chunk in buf[start..start + len].as_chunks::<2>().0 {
            units.push(u16::from_le_bytes([chunk[0], chunk[1]]));
        }
        let name = String::from_utf16_lossy(&units);
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if !event_ignored(&rel) {
            return true;
        }
        if next < 12 {
            break;
        }
        off += next;
    }
    false
}

fn publish(state: &Mutex<WatchState>, root: &Path, branch: Option<String>, changes: Option<Vec<FileChange>>) -> bool {
    let Ok(mut guard) = state.lock() else { return false };
    let changes = changes.map(Arc::new);
    let changed = {
        let Some(slot) = guard.repos.get_mut(root) else { return false };
        let changed = slot.snap.branch != branch || slot.snap.changes.as_deref() != changes.as_deref();
        if changed {
            slot.snap.generation = slot.snap.generation.saturating_add(1);
        }
        slot.snap.root = Some(root.to_path_buf());
        slot.snap.branch = branch;
        slot.snap.changes = changes;
        changed
    };
    if guard.active_root.as_deref() != Some(root) {
        return false;
    }
    let (branch, files) = match guard.repos.get(root) {
        Some(slot) => (slot.snap.branch.clone(), slot.snap.changes.clone()),
        None => return false,
    };
    if changed {
        guard.shown.generation = guard.shown.generation.saturating_add(1);
    }
    guard.shown.root = Some(root.to_path_buf());
    guard.shown.branch = branch;
    guard.shown.changes = files;
    changed
}

fn watch_repo(
    root: PathBuf,
    stop: Arc<AtomicBool>,
    poke: Arc<AtomicBool>,
    wake: isize,
    state: Arc<Mutex<WatchState>>,
    ctx: egui::Context,
) {
    let mut work = DirWatch::open(&root, "");
    let mut git = gitinfo::git_dir(&root).and_then(|path| DirWatch::open(&path, ".git"));
    let mut pending = false;
    let mut pending_at = Instant::now();
    let mut last_git = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        let run_now = poke.swap(false, Ordering::AcqRel);
        let focused = crate::window_watch::is_focused() && !crate::window_watch::is_minimized();
        let debounced = pending && pending_at.elapsed() >= DEBOUNCE;
        let safety = focused && last_git.elapsed() >= SAFETY;
        if run_now || (focused && (debounced || safety)) {
            let branch = gitinfo::branch(&root);
            let changes = gitinfo::changes(&root);
            if publish(&state, &root, branch, changes) {
                crate::window_watch::wake(&ctx);
            }
            last_git = Instant::now();
            // git status rewrites `.git/index`; drop that burst or it schedules another status.
            drain_self_events(work.as_mut(), git.as_mut(), wake, Duration::from_millis(800));
            pending = false;
            continue;
        }
        let timeout = wait_timeout(focused, pending, pending_at, last_git);
        match wait_dirs(work.as_ref(), git.as_ref(), wake, timeout) {
            WaitHit::Work => note(work.as_mut().is_some_and(|watch| watch.take_interesting()), &mut pending, &mut pending_at),
            WaitHit::Git => note(git.as_mut().is_some_and(|watch| watch.take_interesting()), &mut pending, &mut pending_at),
            WaitHit::Wake | WaitHit::Timeout => {}
        }
    }
}

fn drain_self_events(mut work: Option<&mut DirWatch>, mut git: Option<&mut DirWatch>, wake: isize, window: Duration) {
    let until = Instant::now() + window;
    while let Some(left) = until.checked_duration_since(Instant::now()) {
        if left.is_zero() {
            break;
        }
        let timeout = left.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        let hit = wait_dirs(work.as_deref(), git.as_deref(), wake, timeout);
        match hit {
            WaitHit::Work => {
                if let Some(watch) = work.as_mut() {
                    let _ = watch.take_interesting();
                }
            }
            WaitHit::Git => {
                if let Some(watch) = git.as_mut() {
                    let _ = watch.take_interesting();
                }
            }
            WaitHit::Wake | WaitHit::Timeout => break,
        }
    }
}

fn note(interesting: bool, pending: &mut bool, pending_at: &mut Instant) {
    if interesting {
        *pending = true;
        *pending_at = Instant::now();
    }
}

fn wait_timeout(focused: bool, pending: bool, pending_at: Instant, last_git: Instant) -> u32 {
    if !focused {
        return u32::MAX;
    }
    let mut left = SAFETY.saturating_sub(last_git.elapsed());
    if pending {
        left = left.min(DEBOUNCE.saturating_sub(pending_at.elapsed()));
    }
    left.as_millis().min(u128::from(u32::MAX - 1)) as u32
}

#[derive(Clone, Copy)]
enum WaitHit {
    Wake,
    Work,
    Git,
    Timeout,
}

fn wait_dirs(work: Option<&DirWatch>, git: Option<&DirWatch>, wake: isize, timeout: u32) -> WaitHit {
    use windows_sys::Win32::Foundation::{FALSE, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::WaitForMultipleObjects;
    let mut handles: [HANDLE; 3] = [std::ptr::null_mut(); 3];
    let mut which = [WaitHit::Wake; 3];
    let mut n = 0usize;
    if let Some(watch) = work.filter(|watch| watch.alive) {
        handles[n] = watch.event;
        which[n] = WaitHit::Work;
        n += 1;
    }
    if let Some(watch) = git.filter(|watch| watch.alive) {
        handles[n] = watch.event;
        which[n] = WaitHit::Git;
        n += 1;
    }
    handles[n] = wake as HANDLE;
    which[n] = WaitHit::Wake;
    n += 1;
    let rc = unsafe { WaitForMultipleObjects(n as u32, handles.as_ptr(), FALSE, timeout) };
    if rc == WAIT_TIMEOUT {
        return WaitHit::Timeout;
    }
    let idx = rc.wrapping_sub(WAIT_OBJECT_0) as usize;
    if idx < n { which[idx] } else { WaitHit::Wake }
}

struct DirWatch {
    dir: windows_sys::Win32::Foundation::HANDLE,
    event: windows_sys::Win32::Foundation::HANDLE,
    over: Box<windows_sys::Win32::System::IO::OVERLAPPED>,
    buf: Vec<u32>,
    prefix: &'static str,
    alive: bool,
    armed: bool,
}

impl DirWatch {
    fn open(path: &Path, prefix: &'static str) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::Storage::FileSystem::{
            CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_SHARE_DELETE,
            FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        };
        use windows_sys::Win32::System::IO::OVERLAPPED;
        use windows_sys::Win32::System::Threading::CreateEventW;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        unsafe {
            let dir = CreateFileW(
                wide.as_ptr(),
                FILE_LIST_DIRECTORY,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                std::ptr::null_mut(),
            );
            if dir.is_null() || dir == INVALID_HANDLE_VALUE {
                log::debug!("git watch: cannot open {}", path.display());
                return None;
            }
            let event = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
            if event.is_null() {
                CloseHandle(dir);
                return None;
            }
            let mut watch = Self {
                dir,
                event,
                over: Box::new(OVERLAPPED { hEvent: event, ..OVERLAPPED::default() }),
                buf: vec![0u32; 16 * 1024],
                prefix,
                alive: true,
                armed: false,
            };
            if !watch.arm() {
                return None;
            }
            Some(watch)
        }
    }

    fn arm(&mut self) -> bool {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_IO_PENDING};
        use windows_sys::Win32::Storage::FileSystem::{
            ReadDirectoryChangesW, FILE_NOTIFY_CHANGE_CREATION, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
            FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
        };
        const FILTER: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_CREATION;
        let bytes = (self.buf.len() * std::mem::size_of::<u32>()) as u32;
        let ok = unsafe {
            ReadDirectoryChangesW(self.dir, self.buf.as_mut_ptr().cast(), bytes, 1, FILTER, std::ptr::null_mut(), self.over.as_mut(), None)
        };
        if ok == 0 {
            let err = unsafe { GetLastError() };
            if err != ERROR_IO_PENDING {
                log::debug!("git watch: ReadDirectoryChangesW failed ({err})");
                self.alive = false;
                return false;
            }
        }
        self.armed = true;
        true
    }

    fn take_interesting(&mut self) -> bool {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOTIFY_ENUM_DIR};
        use windows_sys::Win32::System::IO::GetOverlappedResult;
        if !self.armed {
            return false;
        }
        let mut got = 0u32;
        let ok = unsafe { GetOverlappedResult(self.dir, self.over.as_ref(), &mut got, 0) };
        self.armed = false;
        let interesting = if ok == 0 {
            // shortcut: overflow (ERROR_NOTIFY_ENUM_DIR) has no names, so this batch does not refresh; the 60 s poll covers a missed edit.
            let _ = (unsafe { GetLastError() }, ERROR_NOTIFY_ENUM_DIR);
            false
        } else if got == 0 {
            false
        } else {
            let n = (got as usize).min(self.buf.len() * std::mem::size_of::<u32>());
            let bytes = unsafe { std::slice::from_raw_parts(self.buf.as_ptr().cast::<u8>(), n) };
            notify_bytes(bytes, self.prefix)
        };
        if !self.arm() {
            self.alive = false;
        }
        interesting
    }
}

impl Drop for DirWatch {
    fn drop(&mut self) {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult};
        unsafe {
            if self.armed && !self.dir.is_null() && self.dir != INVALID_HANDLE_VALUE {
                CancelIoEx(self.dir, self.over.as_ref());
                let mut got = 0u32;
                GetOverlappedResult(self.dir, self.over.as_ref(), &mut got, 1);
                self.armed = false;
            }
            if !self.dir.is_null() && self.dir != INVALID_HANDLE_VALUE {
                CloseHandle(self.dir);
                self.dir = std::ptr::null_mut();
            }
            if !self.event.is_null() {
                CloseHandle(self.event);
                self.event = std::ptr::null_mut();
            }
        }
    }
}

fn create_event() -> Option<isize> {
    use windows_sys::Win32::System::Threading::CreateEventW;
    let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
    if handle.is_null() { None } else { Some(handle as isize) }
}

fn signal_event(wake: isize) {
    if wake == 0 {
        return;
    }
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::Threading::SetEvent;
    unsafe { SetEvent(wake as HANDLE) };
}

fn close_handle(wake: isize) {
    if wake == 0 {
        return;
    }
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    unsafe { CloseHandle(wake as HANDLE) };
}

#[cfg(test)]
mod tests {
    use super::{event_ignored, notify_bytes};

    #[test]
    fn object_build_and_modules_events_do_not_refresh_git() {
        assert!(event_ignored(".git/objects/ab/cd"));
        assert!(event_ignored(r".git\objects\pack\x.pack"));
        assert!(event_ignored("target/debug/ankar.exe"));
        assert!(event_ignored("node_modules/leftpad/index.js"));
        assert!(event_ignored("crates/foo/target/x"));
        assert!(!event_ignored(".git/HEAD"));
        assert!(!event_ignored(".git/index"));
        assert!(!event_ignored(".git/refs/heads/main"));
        assert!(!event_ignored("src/main.rs"));
        let mut buf = Vec::new();
        push_notify(&mut buf, "target/debug/foo", true);
        push_notify(&mut buf, ".git/objects/aa/bb", false);
        assert!(!notify_bytes(&buf, ""));
        let mut buf = Vec::new();
        push_notify(&mut buf, "objects/aa/bb", false);
        assert!(!notify_bytes(&buf, ".git"));
        let mut buf = Vec::new();
        push_notify(&mut buf, "HEAD", false);
        assert!(notify_bytes(&buf, ".git"));
        let mut buf = Vec::new();
        push_notify(&mut buf, "target/x", true);
        push_notify(&mut buf, "src/main.rs", false);
        assert!(notify_bytes(&buf, ""));
    }

    fn push_notify(buf: &mut Vec<u8>, name: &str, more: bool) {
        let wide: Vec<u16> = name.encode_utf16().collect();
        let name_bytes = wide.len() * 2;
        let aligned = (12 + name_bytes + 3) & !3;
        let next = if more { aligned as u32 } else { 0 };
        buf.extend_from_slice(&next.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&(name_bytes as u32).to_le_bytes());
        for unit in wide {
            buf.extend_from_slice(&unit.to_le_bytes());
        }
        while !buf.len().is_multiple_of(4) {
            buf.push(0);
        }
    }
}
