//! Local machine facts for the Home tab. One background read, cached in memory.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const DASH: &str = "—";

static BUSY: AtomicBool = AtomicBool::new(false);
static CACHE: Mutex<Option<Snapshot>> = Mutex::new(None);

/// Display text for one machine. Missing values are "—".
/// `battery` is `None` when there is no battery, so the row can be skipped.
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub user_host: String,
    pub os: String,
    pub kernel_arch: String,
    pub uptime: String,
    pub shell: String,
    pub display: String,
    pub cpu: String,
    pub gpu: String,
    pub memory: String,
    pub disk: String,
    pub battery: Option<String>,
    pub locale: String,
    pub version: String,
}

/// Spawn the collector. Returns immediately. A second call while a read is in
/// flight is ignored (same rule as [`refresh`]).
pub fn start(shell: String) {
    refresh(shell);
}

/// Read again, unless a read is already running.
pub fn refresh(shell: String) {
    if BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("ankar-sysinfo".into())
        .spawn(move || {
            struct Clear;
            impl Drop for Clear {
                fn drop(&mut self) {
                    BUSY.store(false, Ordering::Release);
                }
            }
            let _clear = Clear;
            let snap = collect(&shell);
            if let Ok(mut slot) = CACHE.lock() {
                *slot = Some(snap);
            }
            #[cfg(debug_assertions)]
            crate::procs::memlog("home sysinfo");
        });
    if let Err(err) = spawned {
        BUSY.store(false, Ordering::Release);
        log::warn!("system info thread failed to start: {err}");
    }
}

/// True while a read is in flight (first load or the Home refresh button).
#[allow(dead_code)]
pub fn busy() -> bool {
    BUSY.load(Ordering::Acquire)
}

/// `None` until the first read finishes.
pub fn snapshot() -> Option<Snapshot> {
    CACHE.lock().ok().and_then(|slot| slot.clone())
}

fn collect(shell: &str) -> Snapshot {
    #[cfg(windows)]
    {
        win::collect(shell)
    }
    #[cfg(not(windows))]
    {
        Snapshot {
            user_host: format_user_host(None, None),
            os: format_os(None, None, None, None),
            kernel_arch: format_kernel(None, None, None),
            uptime: format_uptime(None),
            shell: or_dash(shell),
            display: format_display(None, None, None, None),
            cpu: format_cpu(None, None),
            gpu: or_dash(""),
            memory: format_gb_pair(None, None),
            disk: format_disk(None, None),
            battery: None,
            locale: format_locale(None, None),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn or_dash(value: &str) -> String {
    nonempty(Some(value))
        .map(str::to_string)
        .unwrap_or_else(|| DASH.into())
}

fn format_user_host(user: Option<&str>, host: Option<&str>) -> String {
    match (nonempty(user), nonempty(host)) {
        (Some(user), Some(host)) => format!("{user}@{host}"),
        (Some(user), None) => user.to_string(),
        (None, Some(host)) => host.to_string(),
        (None, None) => DASH.into(),
    }
}

fn format_os(
    name: Option<&str>,
    display: Option<&str>,
    build: Option<&str>,
    ubr: Option<u32>,
) -> String {
    let mut parts = Vec::new();
    if let Some(name) = nonempty(name) {
        parts.push(name.to_string());
    }
    if let Some(display) = nonempty(display) {
        parts.push(display.to_string());
    }
    if let Some(build) = nonempty(build) {
        match ubr {
            Some(ubr) => parts.push(format!("(Build {build}.{ubr})")),
            None => parts.push(format!("(Build {build})")),
        }
    }
    if parts.is_empty() {
        DASH.into()
    } else {
        parts.join(" ")
    }
}

fn format_kernel(build: Option<&str>, ubr: Option<u32>, arch: Option<&str>) -> String {
    let nt = match (nonempty(build), ubr) {
        (Some(build), Some(ubr)) => Some(format!("NT {build}.{ubr}")),
        (Some(build), None) => Some(format!("NT {build}")),
        _ => None,
    };
    match (nt, nonempty(arch)) {
        (Some(nt), Some(arch)) => format!("{nt} · {arch}"),
        (Some(nt), None) => nt,
        (None, Some(arch)) => arch.to_string(),
        (None, None) => DASH.into(),
    }
}

fn format_uptime(ms: Option<u64>) -> String {
    let Some(ms) = ms else {
        return DASH.into();
    };
    let secs = ms / 1000;
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3_600;
    let mins = (secs % 3_600) / 60;
    if days > 0 {
        if hours > 0 {
            format!("{days}d {hours}h")
        } else {
            format!("{days}d")
        }
    } else if hours > 0 {
        if mins > 0 {
            format!("{hours}h {mins}m")
        } else {
            format!("{hours}h")
        }
    } else if mins > 0 {
        format!("{mins}m")
    } else {
        format!("{secs}s")
    }
}

fn gb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_073_741_824.0)
}

/// Rounded 0..=100. `None` when the total is zero so the text stays "0.0 / 0.0 GB".
fn usage_percent(used: u64, total: u64) -> Option<u32> {
    if total == 0 {
        return None;
    }
    let pct = (used as u128 * 100 + total as u128 / 2) / total as u128;
    Some(u32::try_from(pct).unwrap_or(100).min(100))
}

fn format_gb_pair(used: Option<u64>, total: Option<u64>) -> String {
    match (used, total) {
        (Some(used), Some(total)) => {
            let body = format!("{} / {} GB", gb(used), gb(total));
            match usage_percent(used, total) {
                Some(pct) => format!("{body} ({pct}%)"),
                None => body,
            }
        }
        (None, Some(total)) => format!("— / {} GB", gb(total)),
        (Some(used), None) => format!("{} GB", gb(used)),
        (None, None) => DASH.into(),
    }
}

fn format_disk(used: Option<u64>, total: Option<u64>) -> String {
    let body = format_gb_pair(used, total);
    if body == DASH {
        body
    } else {
        format!("C: {body}")
    }
}

fn format_display(
    w: Option<u32>,
    h: Option<u32>,
    hz: Option<u32>,
    scale_pct: Option<u32>,
) -> String {
    let Some((w, h)) = w.zip(h).filter(|&(w, h)| w > 0 && h > 0) else {
        return DASH.into();
    };
    let mut text = format!("{w}×{h}");
    if let Some(hz) = hz.filter(|hz| *hz > 1) {
        text.push_str(&format!(" @ {hz} Hz"));
    }
    if let Some(scale) = scale_pct.filter(|scale| *scale > 0) {
        text.push_str(&format!(" · {scale}%"));
    }
    text
}

fn format_cpu(name: Option<&str>, cores: Option<u32>) -> String {
    let cores = cores.filter(|n| *n > 0).map(|n| {
        if n == 1 {
            "1 core".to_string()
        } else {
            format!("{n} cores")
        }
    });
    match (nonempty(name), cores) {
        (Some(name), Some(cores)) => format!("{name} · {cores}"),
        (Some(name), None) => name.to_string(),
        (None, Some(cores)) => cores,
        (None, None) => DASH.into(),
    }
}

fn format_locale(system: Option<&str>, user: Option<&str>) -> String {
    match (nonempty(system), nonempty(user)) {
        (Some(system), Some(user)) if system != user => format!("{system} / {user}"),
        (Some(system), _) => system.to_string(),
        (None, Some(user)) => user.to_string(),
        (None, None) => DASH.into(),
    }
}

#[cfg(windows)]
mod win {
    use super::{
        format_cpu, format_disk, format_display, format_gb_pair, format_kernel, format_locale,
        format_os, format_uptime, format_user_host, or_dash, Snapshot, DASH,
    };
    use std::ptr;
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, FILETIME};
    use windows_sys::Win32::Globalization::{GetSystemDefaultLocaleName, GetUserDefaultLocaleName};
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS,
    };
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE,
        KEY_READ, KEY_WOW64_64KEY, REG_DWORD, REG_EXPAND_SZ, REG_SZ,
    };
    use windows_sys::Win32::System::SystemInformation::{
        GetNativeSystemInfo, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
        PROCESSOR_ARCHITECTURE_AMD64, PROCESSOR_ARCHITECTURE_ARM, PROCESSOR_ARCHITECTURE_ARM64,
        PROCESSOR_ARCHITECTURE_IA64, PROCESSOR_ARCHITECTURE_INTEL, SYSTEM_INFO,
    };
    use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;

    const NO_BATTERY: u8 = 128;
    const CHARGING: u8 = 8;
    const FLAG_UNKNOWN: u8 = 255;

    struct RegKey(HKEY);

    impl Drop for RegKey {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { RegCloseKey(self.0) };
            }
        }
    }

    pub fn collect(shell: &str) -> Snapshot {
        let (build, ubr, os) = read_os();
        let (arch, cores) = read_arch_and_cores();
        let (mem_used, mem_total) = read_memory();
        let (disk_used, disk_total) = read_disk();
        let (width, height, hz, scale) = read_display();
        let (user_locale, system_locale) = read_locales();
        Snapshot {
            user_host: format_user_host(
                env_text("USERNAME").as_deref(),
                env_text("COMPUTERNAME").as_deref(),
            ),
            os,
            kernel_arch: format_kernel(build.as_deref(), ubr, arch.as_deref()),
            uptime: format_uptime(Some(unsafe { GetTickCount64() })),
            shell: or_dash(shell),
            display: format_display(width, height, hz, scale),
            cpu: format_cpu(read_cpu_name().as_deref(), cores),
            gpu: read_gpu()
                .map(|name| or_dash(&name))
                .unwrap_or_else(|| DASH.into()),
            memory: format_gb_pair(mem_used, mem_total),
            disk: format_disk(disk_used, disk_total),
            battery: read_battery(),
            locale: format_locale(system_locale.as_deref(), user_locale.as_deref()),
            version: env!("CARGO_PKG_VERSION").into(),
        }
    }

    fn env_text(key: &str) -> Option<String> {
        std::env::var(key)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open_key(parent: HKEY, path: &str) -> Option<RegKey> {
        let path = wide(path);
        let mut out = ptr::null_mut();
        // SAFETY: `path` is null-terminated; `out` is written only on success and closed in Drop.
        let rc = unsafe {
            RegOpenKeyExW(
                parent,
                path.as_ptr(),
                0,
                KEY_READ | KEY_WOW64_64KEY,
                &mut out,
            )
        };
        if rc != ERROR_SUCCESS || out.is_null() {
            None
        } else {
            Some(RegKey(out))
        }
    }

    fn query_sz(key: &RegKey, name: &str) -> Option<String> {
        let name = wide(name);
        let mut buf = [0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let mut kind = 0u32;
        // SAFETY: `name` is null-terminated; `buf` covers `len` bytes.
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                buf.as_mut_ptr().cast(),
                &mut len,
            )
        };
        if rc != ERROR_SUCCESS || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
            return None;
        }
        let chars = (len as usize / 2).min(buf.len());
        let chars = buf[..chars].iter().position(|&c| c == 0).unwrap_or(chars);
        let text = String::from_utf16_lossy(&buf[..chars]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }

    fn query_dword(key: &RegKey, name: &str) -> Option<u32> {
        let name = wide(name);
        let mut raw = [0u8; 4];
        let mut len = 4u32;
        let mut kind = 0u32;
        // SAFETY: `name` is null-terminated; `raw` is 4 bytes and `len` says so.
        let rc = unsafe {
            RegQueryValueExW(
                key.0,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                raw.as_mut_ptr(),
                &mut len,
            )
        };
        if rc != ERROR_SUCCESS || kind != REG_DWORD || len < 4 {
            None
        } else {
            Some(u32::from_le_bytes(raw))
        }
    }

    fn read_os() -> (Option<String>, Option<u32>, String) {
        let Some(key) = open_key(
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        ) else {
            return (None, None, DASH.into());
        };
        let name = query_sz(&key, "ProductName");
        let display = query_sz(&key, "DisplayVersion");
        let build = query_sz(&key, "CurrentBuildNumber");
        let ubr = query_dword(&key, "UBR");
        let os = format_os(name.as_deref(), display.as_deref(), build.as_deref(), ubr);
        (build, ubr, os)
    }

    fn read_arch_and_cores() -> (Option<String>, Option<u32>) {
        let mut info = SYSTEM_INFO::default();
        // SAFETY: `info` is a full SYSTEM_INFO; the call only writes that struct.
        unsafe { GetNativeSystemInfo(&mut info) };
        // SAFETY: reading the architecture half of the dwOemId union.
        let arch = unsafe { info.Anonymous.Anonymous.wProcessorArchitecture };
        let label = match arch {
            PROCESSOR_ARCHITECTURE_AMD64 => Some("x64"),
            PROCESSOR_ARCHITECTURE_INTEL => Some("x86"),
            PROCESSOR_ARCHITECTURE_ARM64 => Some("ARM64"),
            PROCESSOR_ARCHITECTURE_ARM => Some("ARM"),
            PROCESSOR_ARCHITECTURE_IA64 => Some("IA64"),
            _ => None,
        };
        // shortcut: this count stops at 64 logical processors in the current group.
        let cores = (info.dwNumberOfProcessors > 0).then_some(info.dwNumberOfProcessors);
        (label.map(str::to_string), cores)
    }

    fn read_cpu_name() -> Option<String> {
        let key = open_key(
            HKEY_LOCAL_MACHINE,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        )?;
        query_sz(&key, "ProcessorNameString")
            .map(|name| name.split_whitespace().collect::<Vec<_>>().join(" "))
    }

    fn is_software_adapter(name: &str) -> bool {
        let name = name.to_ascii_lowercase();
        [
            "basic display",
            "basic render",
            "remote display",
            "hyper-v",
            "indirect display",
            "virtual display",
        ]
        .iter()
        .any(|needle| name.contains(needle))
    }

    fn read_gpu() -> Option<String> {
        let class = open_key(
            HKEY_LOCAL_MACHINE,
            r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}",
        )?;
        let mut fallback = None;
        for index in 0..64u32 {
            let mut name = [0u16; 64];
            let mut name_len = name.len() as u32;
            // SAFETY: `name` holds `name_len` wchar slots; the other outputs are unused.
            let rc = unsafe {
                RegEnumKeyExW(
                    class.0,
                    index,
                    name.as_mut_ptr(),
                    &mut name_len,
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut::<FILETIME>(),
                )
            };
            if rc == ERROR_NO_MORE_ITEMS {
                break;
            }
            if rc != ERROR_SUCCESS {
                continue;
            }
            let sub = String::from_utf16_lossy(&name[..name_len as usize]);
            if sub.len() != 4 || !sub.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            let Some(child) = open_key(class.0, &sub) else {
                continue;
            };
            let Some(desc) = query_sz(&child, "DriverDesc") else {
                continue;
            };
            if is_software_adapter(&desc) {
                if fallback.is_none() {
                    fallback = Some(desc);
                }
                continue;
            }
            return Some(desc);
        }
        fallback
    }

    fn read_memory() -> (Option<u64>, Option<u64>) {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            dwMemoryLoad: 0,
            ullTotalPhys: 0,
            ullAvailPhys: 0,
            ullTotalPageFile: 0,
            ullAvailPageFile: 0,
            ullTotalVirtual: 0,
            ullAvailVirtual: 0,
            ullAvailExtendedVirtual: 0,
        };
        // SAFETY: `dwLength` is set, which is what GlobalMemoryStatusEx requires.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 || status.ullTotalPhys == 0 {
            return (None, None);
        }
        let used = status.ullTotalPhys.saturating_sub(status.ullAvailPhys);
        (Some(used), Some(status.ullTotalPhys))
    }

    fn read_disk() -> (Option<u64>, Option<u64>) {
        let path = wide("C:\\");
        let mut caller = 0u64;
        let mut total = 0u64;
        let mut free = 0u64;
        // SAFETY: `path` is null-terminated; the three u64 outputs are real locals.
        let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut caller, &mut total, &mut free) };
        if ok == 0 || total == 0 {
            return (None, None);
        }
        (Some(total.saturating_sub(free)), Some(total))
    }

    fn read_display() -> (Option<u32>, Option<u32>, Option<u32>, Option<u32>) {
        let mut mode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..DEVMODEW::default()
        };
        // SAFETY: `dmSize` is set; a null device name asks for the primary display.
        let ok = unsafe { EnumDisplaySettingsW(ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) };
        if ok == 0 || mode.dmPelsWidth == 0 || mode.dmPelsHeight == 0 {
            return (None, None, None, None);
        }
        let hz = (mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency);
        // SAFETY: GetDpiForSystem takes no pointers. 0 means the API gave nothing usable.
        let dpi = unsafe { GetDpiForSystem() };
        let scale = (dpi >= 96).then_some(dpi.saturating_mul(100) / 96);
        (Some(mode.dmPelsWidth), Some(mode.dmPelsHeight), hz, scale)
    }

    fn read_battery() -> Option<String> {
        let mut status = SYSTEM_POWER_STATUS {
            ACLineStatus: 0,
            BatteryFlag: 0,
            BatteryLifePercent: 0,
            SystemStatusFlag: 0,
            BatteryLifeTime: 0,
            BatteryFullLifeTime: 0,
        };
        // SAFETY: `status` is a full SYSTEM_POWER_STATUS.
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            return None;
        }
        battery_line(
            status.ACLineStatus,
            status.BatteryFlag,
            status.BatteryLifePercent,
        )
    }

    fn battery_line(ac: u8, flag: u8, percent: u8) -> Option<String> {
        if flag == FLAG_UNKNOWN {
            return (percent <= 100)
                .then(|| format_battery(Some(percent), ac == 1 && percent < 100));
        }
        if flag & NO_BATTERY != 0 {
            return None;
        }
        let pct = (percent <= 100).then_some(percent);
        let charging = flag & CHARGING != 0 || (ac == 1 && pct.is_some_and(|p| p < 100));
        Some(format_battery(pct, charging))
    }

    fn format_battery(percent: Option<u8>, charging: bool) -> String {
        match (percent, charging) {
            (Some(percent), true) => format!("{percent}% · charging"),
            (Some(percent), false) => format!("{percent}%"),
            (None, true) => "charging".into(),
            (None, false) => DASH.into(),
        }
    }

    fn read_locales() -> (Option<String>, Option<String>) {
        (
            locale_name(GetUserDefaultLocaleName),
            locale_name(GetSystemDefaultLocaleName),
        )
    }

    fn locale_name(read: unsafe extern "system" fn(*mut u16, i32) -> i32) -> Option<String> {
        let mut buf = [0u16; 85];
        // SAFETY: `buf` has 85 wchar slots, which is LOCALE_NAME_MAX_LENGTH.
        let n = unsafe { read(buf.as_mut_ptr(), buf.len() as i32) };
        if n <= 1 {
            return None;
        }
        let end = (n as usize - 1).min(buf.len());
        let text = String::from_utf16_lossy(&buf[..end]).trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::{format_disk, format_display, format_gb_pair, format_uptime, usage_percent};

    #[test]
    fn uptime_formats_seconds_minutes_hours_and_days() {
        assert_eq!(format_uptime(None), "—");
        assert_eq!(format_uptime(Some(0)), "0s");
        assert_eq!(format_uptime(Some(45_000)), "45s");
        assert_eq!(format_uptime(Some(90_000)), "1m");
        assert_eq!(format_uptime(Some(3_600_000)), "1h");
        assert_eq!(format_uptime(Some(3_660_000)), "1h 1m");
        assert_eq!(format_uptime(Some(86_400_000)), "1d");
        assert_eq!(format_uptime(Some(90_000_000)), "1d 1h");
    }

    #[test]
    fn bytes_format_as_gib_labelled_gb() {
        assert_eq!(format_gb_pair(None, None), "—");
        assert_eq!(format_gb_pair(Some(0), Some(0)), "0.0 / 0.0 GB");
        let gib = 1024u64 * 1024 * 1024;
        assert_eq!(
            format_gb_pair(Some(gib + gib / 2), Some(2 * gib)),
            "1.5 / 2.0 GB (75%)"
        );
        assert_eq!(format_gb_pair(None, Some(gib)), "— / 1.0 GB");
        assert_eq!(format_gb_pair(Some(gib), None), "1.0 GB");
    }

    #[test]
    fn usage_percent_rounds_and_zero_total_stays_blank() {
        assert_eq!(usage_percent(0, 0), None);
        assert_eq!(usage_percent(143, 319), Some(45));
        let gib = 1024u64 * 1024 * 1024;
        assert_eq!(usage_percent(9 * gib, 20 * gib), Some(45));
        assert_eq!(
            format_gb_pair(Some(9 * gib), Some(20 * gib)),
            "9.0 / 20.0 GB (45%)"
        );
        assert_eq!(
            format_disk(Some(9 * gib), Some(20 * gib)),
            "C: 9.0 / 20.0 GB (45%)"
        );
    }

    #[test]
    fn display_string_keeps_only_the_parts_the_api_returned() {
        assert_eq!(format_display(None, None, None, None), "—");
        assert_eq!(format_display(Some(1920), None, Some(60), Some(150)), "—");
        assert_eq!(format_display(Some(0), Some(1080), Some(60), None), "—");
        assert_eq!(
            format_display(Some(1920), Some(1080), None, None),
            "1920×1080"
        );
        assert_eq!(
            format_display(Some(1920), Some(1080), Some(1), None),
            "1920×1080"
        );
        assert_eq!(
            format_display(Some(1920), Some(1080), Some(144), None),
            "1920×1080 @ 144 Hz"
        );
        assert_eq!(
            format_display(Some(1920), Some(1080), None, Some(100)),
            "1920×1080 · 100%"
        );
        assert_eq!(
            format_display(Some(2560), Some(1440), Some(60), Some(150)),
            "2560×1440 @ 60 Hz · 150%"
        );
    }
}
