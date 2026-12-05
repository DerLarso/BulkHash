use crate::app::state::{ActiveScanSummary, LoadedDiffSummary, LoadedSnapshotSummary};
use crate::core::{
    hash_manager::HashAlgorithm,
    io::{
        compression::{CompressionPreset, DEFAULT_COMPRESSION_LEVEL},
        migration::{CURRENT_FORMAT_VERSION, MIN_SUPPORTED_FORMAT_VERSION},
    },
};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Window label of the primary desktop window configured in `tauri.conf.json`.
pub const MAIN_WINDOW_LABEL: &str = "main";

/// File extension (without leading dot) used by `BulkHash` snapshot archives.
pub const SNAPSHOT_FILE_EXTENSION: &str = "hashed";

/// Default bundle identifier fallback when running outside a full Tauri config context.
pub const DEFAULT_APP_IDENTIFIER: &str = "de.derlarso.BulkHash";

/// Linux `WebKitGTK` environment variable used to avoid DMABUF rendering crashes under Wayland.
pub const NV_DISABLE_EXPLICIT_SYNC_ENV_VAR: &str = "__NV_DISABLE_EXPLICIT_SYNC";

/// Linux `GTK3` environment variable that routes `GtkFileChooserNative` through XDG Desktop Portal
/// (opening native KDE/Dolphin or GNOME file dialogs with editable path bars and portal mounts).
pub const GTK_USE_PORTAL_ENV_VAR: &str = "GTK_USE_PORTAL";

/// Static application identity metadata derived from `Cargo.toml` and `tauri.conf.json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppIdentity {
    pub name: String,
    pub version: String,
    pub identifier: String,
    pub description: String,
}

impl AppIdentity {
    /// Builds default identity metadata from Cargo package metadata.
    #[must_use]
    pub fn from_cargo_metadata() -> Self {
        Self {
            name: String::from(env!("CARGO_PKG_NAME")),
            version: String::from(env!("CARGO_PKG_VERSION")),
            identifier: String::from(DEFAULT_APP_IDENTIFIER),
            description: String::from(env!("CARGO_PKG_DESCRIPTION")),
        }
    }

    /// Builds identity metadata from Tauri's resolved [`tauri::PackageInfo`] and [`tauri::Config`].
    #[must_use]
    pub fn from_tauri(package_info: &tauri::PackageInfo, config: &tauri::Config) -> Self {
        let name = config
            .product_name
            .clone()
            .filter(|product| !product.trim().is_empty())
            .unwrap_or_else(|| package_info.name.clone());

        Self {
            name,
            version: package_info.version.to_string(),
            identifier: config.identifier.clone(),
            description: package_info.description.to_string(),
        }
    }
}

impl Default for AppIdentity {
    fn default() -> Self {
        Self::from_cargo_metadata()
    }
}

/// Host operating system, CPU parallelism, and graphics-runtime metadata.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlatformInfo {
    pub os: String,
    pub arch: String,
    pub family: String,
    pub available_parallelism: usize,
    pub default_rayon_threads: usize,
    pub wayland_detected: bool,
    pub webkit_dmabuf_disabled: bool,
    pub elevated_scan_supported: bool,
    pub custom_titlebar_supported: bool,
}

impl PlatformInfo {
    /// Returns `true` on desktop operating systems that support borderless windows with a custom
    /// titlebar (`Linux`, `Windows`, and `macOS`).
    #[must_use]
    pub const fn is_custom_titlebar_supported() -> bool {
        cfg!(any(
            target_os = "linux",
            target_os = "windows",
            target_os = "macos"
        ))
    }

    /// Probes the current host platform and threading environment.
    #[must_use]
    pub fn detect() -> Self {
        let available_parallelism =
            std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
        let default_rayon_threads = rayon::current_num_threads();
        let wayland_detected = cfg!(target_os = "linux")
            && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|val| !val.is_empty());
        let webkit_dmabuf_disabled = std::env::var_os(NV_DISABLE_EXPLICIT_SYNC_ENV_VAR)
            .is_some_and(|val| val == "1" || val.eq_ignore_ascii_case("true"));
        let elevated_scan_supported = crate::app::elevated_scan::is_elevated_scan_supported();
        let custom_titlebar_supported = Self::is_custom_titlebar_supported();

        Self {
            os: String::from(std::env::consts::OS),
            arch: String::from(std::env::consts::ARCH),
            family: String::from(std::env::consts::FAMILY),
            available_parallelism,
            default_rayon_threads,
            wayland_detected,
            webkit_dmabuf_disabled,
            elevated_scan_supported,
            custom_titlebar_supported,
        }
    }
}

/// Frontend-ready descriptor for a single supported [`HashAlgorithm`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AlgorithmDescriptor {
    pub id: HashAlgorithm,
    pub name: String,
    pub hex_len: usize,
    pub digest_bytes: usize,
    pub cryptographic: bool,
    pub is_default: bool,
}

impl AlgorithmDescriptor {
    /// Builds a descriptor from a [`HashAlgorithm`] variant.
    #[must_use]
    pub fn from_algorithm(algorithm: HashAlgorithm) -> Self {
        let hex_len = algorithm.hex_len();
        Self {
            id: algorithm,
            name: String::from(algorithm.display_name()),
            hex_len,
            digest_bytes: hex_len / 2,
            cryptographic: algorithm.is_cryptographic(),
            is_default: algorithm == HashAlgorithm::default(),
        }
    }
}

/// Frontend-ready descriptor for a named `.hashed` ZIP [`CompressionPreset`].
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CompressionPresetDescriptor {
    pub preset: CompressionPreset,
    pub name: String,
    pub level: u8,
    pub is_default: bool,
}

impl CompressionPresetDescriptor {
    /// Builds a descriptor from a [`CompressionPreset`] variant.
    #[must_use]
    pub fn from_preset(preset: CompressionPreset) -> Self {
        Self {
            preset,
            name: String::from(preset.as_str()),
            level: preset.level().level(),
            is_default: preset == CompressionPreset::default(),
        }
    }
}

/// Snapshot format and hashing capabilities exposed by the Rust backend.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FormatCapabilities {
    pub file_extension: String,
    pub current_version: usize,
    pub min_supported_version: usize,
    pub supports_encryption: bool,
    pub default_algorithm: HashAlgorithm,
    pub supported_algorithms: Vec<AlgorithmDescriptor>,
    pub default_compression_level: u8,
    pub compression_presets: Vec<CompressionPresetDescriptor>,
}

impl FormatCapabilities {
    /// Collects the backend's compiled snapshot format and algorithm capabilities.
    #[must_use]
    pub fn current() -> Self {
        let supported_algorithms = HashAlgorithm::all()
            .iter()
            .copied()
            .map(AlgorithmDescriptor::from_algorithm)
            .collect();
        let compression_presets = CompressionPreset::ALL
            .iter()
            .copied()
            .map(CompressionPresetDescriptor::from_preset)
            .collect();

        Self {
            file_extension: String::from(SNAPSHOT_FILE_EXTENSION),
            current_version: CURRENT_FORMAT_VERSION,
            min_supported_version: MIN_SUPPORTED_FORMAT_VERSION,
            supports_encryption: true,
            default_algorithm: HashAlgorithm::default(),
            supported_algorithms,
            default_compression_level: DEFAULT_COMPRESSION_LEVEL,
            compression_presets,
        }
    }
}

impl Default for FormatCapabilities {
    fn default() -> Self {
        Self::current()
    }
}

/// OS-standard application directories resolved via Tauri's [`tauri::path::PathResolver`].
#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppDirectories {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_data_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_dir: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_dir: Option<String>,
}

impl AppDirectories {
    /// Resolves all standard `BulkHash` directories from Tauri's path resolver without failing
    /// if any individual OS directory is unavailable.
    #[must_use]
    pub fn resolve_from_path_resolver<R: tauri::Runtime>(
        resolver: &tauri::path::PathResolver<R>,
    ) -> Self {
        Self {
            config_dir: resolver
                .app_config_dir()
                .ok()
                .map(|path| path.to_string_lossy().into_owned()),
            data_dir: resolver
                .app_data_dir()
                .ok()
                .map(|path| path.to_string_lossy().into_owned()),
            local_data_dir: resolver
                .app_local_data_dir()
                .ok()
                .map(|path| path.to_string_lossy().into_owned()),
            cache_dir: resolver
                .app_cache_dir()
                .ok()
                .map(|path| path.to_string_lossy().into_owned()),
            log_dir: resolver
                .app_log_dir()
                .ok()
                .map(|path| path.to_string_lossy().into_owned()),
        }
    }

    /// Ensures writable base directories (`config_dir`, `data_dir`) exist on disk.
    ///
    /// Returns a list of non-fatal `(directory_name, error_message)` pairs if creation failed.
    #[must_use]
    pub fn ensure_base_directories(&self) -> Vec<(String, String)> {
        let mut errors = Vec::new();
        for (label, maybe_dir) in [
            ("config_dir", self.config_dir.as_deref()),
            ("data_dir", self.data_dir.as_deref()),
        ] {
            if let Some(dir) = maybe_dir
                && let Err(err) = fs::create_dir_all(dir)
            {
                errors.push((String::from(label), err.to_string()));
            }
        }
        errors
    }

    #[must_use]
    pub fn config_path(&self) -> Option<PathBuf> {
        self.config_dir.as_deref().map(PathBuf::from)
    }

    #[must_use]
    pub fn data_path(&self) -> Option<PathBuf> {
        self.data_dir.as_deref().map(PathBuf::from)
    }

    #[must_use]
    pub fn local_data_path(&self) -> Option<PathBuf> {
        self.local_data_dir.as_deref().map(PathBuf::from)
    }

    #[must_use]
    pub fn cache_path(&self) -> Option<PathBuf> {
        self.cache_dir.as_deref().map(PathBuf::from)
    }

    #[must_use]
    pub fn log_path(&self) -> Option<PathBuf> {
        self.log_dir.as_deref().map(PathBuf::from)
    }
}

/// Complete bootstrap information payload returned to the desktop frontend via `get_app_info`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AppInfo {
    pub identity: AppIdentity,
    pub platform: PlatformInfo,
    pub capabilities: FormatCapabilities,
    pub directories: AppDirectories,
    pub initialized: bool,
    #[serde(default)]
    pub custom_titlebar_active: bool,
}

/// Live runtime status snapshot returned to the desktop frontend via `get_app_status`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AppStatus {
    pub initialized: bool,
    pub shutting_down: bool,
    pub uptime_ms: u64,
    pub active_scan_count: usize,
    pub paused_scan_count: usize,
    pub active_scans: Vec<ActiveScanSummary>,
    pub loaded_snapshot_count: usize,
    pub loaded_snapshots: Vec<LoadedSnapshotSummary>,
    #[serde(default)]
    pub loaded_diff_count: usize,
    #[serde(default)]
    pub loaded_diffs: Vec<LoadedDiffSummary>,
    pub pending_startup_paths_count: usize,
    /// Current resident memory usage (RSS / working set) of the `BulkHash` backend process in bytes,
    /// when supported by the host operating system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_usage_bytes: Option<u64>,
    /// Recent total CPU utilization of the `BulkHash` process normalized across all logical CPU
    /// cores (`0.0..=100.0`), when supported by the host operating system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cpu_usage_percent: Option<f64>,
    /// Recent storage read throughput of the `BulkHash` process in bytes per second, when
    /// supported by the host operating system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_bytes_per_second: Option<f64>,
}

/// Parses the `VmRSS:` entry (in KiB) from Linux `/proc/self/status` contents into bytes.
#[cfg(any(target_os = "linux", test))]
#[must_use]
pub fn parse_proc_status_vm_rss_bytes(contents: &str) -> Option<u64> {
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kib = rest.split_whitespace().next()?.parse::<u64>().ok()?;
            return kib.checked_mul(1024);
        }
    }
    None
}

/// Queries the current process's resident memory usage (RSS / working set) in bytes.
///
/// Returns `None` if the host OS does not expose this metric or the query fails.
#[must_use]
pub fn current_process_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = fs::read_to_string("/proc/self/status").ok()?;
        parse_proc_status_vm_rss_bytes(&status)
    }

    #[cfg(target_os = "macos")]
    {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
        // SAFETY: `getrusage` writes into a valid `libc::rusage` buffer for `RUSAGE_SELF`.
        let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        if rc != 0 {
            return None;
        }
        // SAFETY: `getrusage` succeeded and initialized `usage`.
        let usage = unsafe { usage.assume_init() };
        // On macOS, `ru_maxrss` is reported directly in bytes.
        u64::try_from(usage.ru_maxrss).ok()
    }

    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct ProcessMemoryCounters {
            cb: u32,
            page_fault_count: u32,
            peak_working_set_size: usize,
            working_set_size: usize,
            quota_peak_paged_pool_usage: usize,
            quota_paged_pool_usage: usize,
            quota_peak_non_paged_pool_usage: usize,
            quota_non_paged_pool_usage: usize,
            pagefile_usage: usize,
            peak_pagefile_usage: usize,
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn K32GetProcessMemoryInfo(
                process: *mut std::ffi::c_void,
                ppsmem_counters: *mut ProcessMemoryCounters,
                cb: u32,
            ) -> i32;
        }

        let mut counters = ProcessMemoryCounters {
            cb: u32::try_from(std::mem::size_of::<ProcessMemoryCounters>()).ok()?,
            page_fault_count: 0,
            peak_working_set_size: 0,
            working_set_size: 0,
            quota_peak_paged_pool_usage: 0,
            quota_paged_pool_usage: 0,
            quota_peak_non_paged_pool_usage: 0,
            quota_non_paged_pool_usage: 0,
            pagefile_usage: 0,
            peak_pagefile_usage: 0,
        };

        // SAFETY: Calling Win32 `K32GetProcessMemoryInfo` with a valid buffer and current pseudo-handle.
        let ok = unsafe {
            let handle = GetCurrentProcess();
            K32GetProcessMemoryInfo(handle, &raw mut counters, counters.cb)
        };
        if ok == 0 {
            return None;
        }
        u64::try_from(counters.working_set_size).ok()
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// Queries cumulative CPU time (user + kernel across all threads) consumed by the current
/// `BulkHash` process.
#[must_use]
pub fn current_process_cpu_time() -> Option<Duration> {
    #[cfg(unix)]
    {
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
        // SAFETY: `getrusage` writes into a valid `libc::rusage` buffer for `RUSAGE_SELF`.
        let rc = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
        if rc != 0 {
            return None;
        }
        // SAFETY: `getrusage` succeeded and initialized `usage`.
        let usage = unsafe { usage.assume_init() };
        let user_secs = u64::try_from(usage.ru_utime.tv_sec).ok()?;
        let user_nanos = u32::try_from(usage.ru_utime.tv_usec)
            .ok()?
            .checked_mul(1_000)?;
        let sys_secs = u64::try_from(usage.ru_stime.tv_sec).ok()?;
        let sys_nanos = u32::try_from(usage.ru_stime.tv_usec)
            .ok()?
            .checked_mul(1_000)?;
        Some(
            Duration::new(user_secs, user_nanos).saturating_add(Duration::new(sys_secs, sys_nanos)),
        )
    }

    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        #[derive(Default, Clone, Copy)]
        struct FileTime {
            low_date_time: u32,
            high_date_time: u32,
        }

        impl FileTime {
            const fn to_u64(self) -> u64 {
                ((self.high_date_time as u64) << 32) | (self.low_date_time as u64)
            }
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn GetProcessTimes(
                process: *mut std::ffi::c_void,
                creation_time: *mut FileTime,
                exit_time: *mut FileTime,
                kernel_time: *mut FileTime,
                user_time: *mut FileTime,
            ) -> i32;
        }

        let mut creation = FileTime::default();
        let mut exit = FileTime::default();
        let mut kernel = FileTime::default();
        let mut user = FileTime::default();

        // SAFETY: Calling Win32 `GetProcessTimes` with valid `FileTime` pointers and current handle.
        let ok = unsafe {
            let handle = GetCurrentProcess();
            GetProcessTimes(
                handle,
                &raw mut creation,
                &raw mut exit,
                &raw mut kernel,
                &raw mut user,
            )
        };
        if ok == 0 {
            return None;
        }
        // Win32 FILETIME units are 100-nanosecond intervals.
        let total_100ns = kernel.to_u64().saturating_add(user.to_u64());
        let secs = total_100ns / 10_000_000;
        let rem_nanos = u32::try_from((total_100ns % 10_000_000) * 100).ok()?;
        Some(Duration::new(secs, rem_nanos))
    }

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        None
    }
}

/// Computes normalized `0.0..=100.0` process CPU usage percentage from a CPU-time delta, wall-time
/// delta, and logical core count, rounded to one decimal place.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn compute_cpu_usage_percent(
    delta_cpu: Duration,
    delta_wall: Duration,
    logical_cpus: usize,
) -> f64 {
    let wall_secs = delta_wall.as_secs_f64();
    if wall_secs <= 0.0 {
        return 0.0;
    }
    let cores = logical_cpus.max(1) as f64;
    let raw = (delta_cpu.as_secs_f64() / (wall_secs * cores)) * 100.0;
    if !raw.is_finite() {
        return 0.0;
    }
    let clamped = raw.clamp(0.0, 100.0);
    (clamped * 10.0).round() / 10.0
}

const MIN_CPU_SAMPLE_WINDOW: Duration = Duration::from_millis(100);

/// Stateful delta sampler measuring the `BulkHash` process's recent CPU utilization (`0.0..=100.0`).
#[derive(Debug, Default)]
pub struct ProcessCpuSampler {
    last_sample: Option<(Instant, Duration)>,
    last_percent: Option<f64>,
}

impl ProcessCpuSampler {
    /// Creates a new sampler anchored at the current process CPU time.
    #[must_use]
    pub fn new() -> Self {
        let last_sample = current_process_cpu_time().map(|cpu| (Instant::now(), cpu));
        Self {
            last_sample,
            last_percent: None,
        }
    }

    /// Samples current process CPU utilization normalized across `logical_cpus`.
    pub fn sample(&mut self, logical_cpus: usize) -> Option<f64> {
        let current_cpu = current_process_cpu_time()?;
        let now = Instant::now();

        let Some((prev_instant, prev_cpu)) = self.last_sample else {
            self.last_sample = Some((now, current_cpu));
            self.last_percent = Some(0.0);
            return Some(0.0);
        };

        let delta_wall = now.saturating_duration_since(prev_instant);
        if delta_wall < MIN_CPU_SAMPLE_WINDOW {
            return self.last_percent.or(Some(0.0));
        }

        let delta_cpu = current_cpu.saturating_sub(prev_cpu);
        let percent = compute_cpu_usage_percent(delta_cpu, delta_wall, logical_cpus);
        self.last_sample = Some((now, current_cpu));
        self.last_percent = Some(percent);
        Some(percent)
    }
}

/// Parses the `read_bytes:` counter from Linux `/proc/self/io` contents.
#[cfg(any(target_os = "linux", test))]
#[must_use]
pub fn parse_proc_io_read_bytes(contents: &str) -> Option<u64> {
    for line in contents.lines() {
        if let Some(rest) = line.strip_prefix("read_bytes:") {
            return rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    None
}

/// Queries cumulative storage bytes read by the current `BulkHash` process.
#[must_use]
pub fn current_process_read_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let io = fs::read_to_string("/proc/self/io").ok()?;
        parse_proc_io_read_bytes(&io)
    }

    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        #[derive(Default)]
        struct IoCounters {
            read_operation_count: u64,
            write_operation_count: u64,
            other_operation_count: u64,
            read_transfer_count: u64,
            write_transfer_count: u64,
            other_transfer_count: u64,
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn GetProcessIoCounters(
                process: *mut std::ffi::c_void,
                io_counters: *mut IoCounters,
            ) -> i32;
        }

        let mut counters = IoCounters::default();
        // SAFETY: Calling Win32 `GetProcessIoCounters` with a valid buffer and current handle.
        let ok = unsafe {
            let handle = GetCurrentProcess();
            GetProcessIoCounters(handle, &raw mut counters)
        };
        if ok == 0 {
            return None;
        }
        Some(counters.read_transfer_count)
    }

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

/// Computes read throughput in bytes per second from a byte delta and elapsed wall duration.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn compute_bytes_per_second(delta_bytes: u64, delta_wall: Duration) -> f64 {
    let wall_secs = delta_wall.as_secs_f64();
    if wall_secs <= 0.0 {
        return 0.0;
    }
    let raw = delta_bytes as f64 / wall_secs;
    if raw.is_finite() && raw >= 0.0 {
        raw.round()
    } else {
        0.0
    }
}

/// Stateful delta sampler measuring the `BulkHash` process's recent storage read throughput
/// in bytes per second.
#[derive(Debug, Default)]
pub struct ProcessIoSampler {
    last_sample: Option<(Instant, u64)>,
    last_bps: Option<f64>,
}

impl ProcessIoSampler {
    /// Creates a new sampler anchored at the current cumulative process read bytes.
    #[must_use]
    pub fn new() -> Self {
        let last_sample = current_process_read_bytes().map(|bytes| (Instant::now(), bytes));
        Self {
            last_sample,
            last_bps: None,
        }
    }

    /// Samples recent storage read throughput in bytes per second.
    pub fn sample(&mut self) -> Option<f64> {
        let current_bytes = current_process_read_bytes()?;
        let now = Instant::now();

        let Some((prev_instant, prev_bytes)) = self.last_sample else {
            self.last_sample = Some((now, current_bytes));
            self.last_bps = Some(0.0);
            return Some(0.0);
        };

        let delta_wall = now.saturating_duration_since(prev_instant);
        if delta_wall < MIN_CPU_SAMPLE_WINDOW {
            return self.last_bps.or(Some(0.0));
        }

        let delta_bytes = current_bytes.saturating_sub(prev_bytes);
        let bps = compute_bytes_per_second(delta_bytes, delta_wall);
        self.last_sample = Some((now, current_bytes));
        self.last_bps = Some(bps);
        Some(bps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_proc_status_vm_rss() {
        let sample = "Name:\tBulkHash\nVmPeak:\t  120000 kB\nVmRSS:\t   48212 kB\nThreads:\t8\n";
        assert_eq!(parse_proc_status_vm_rss_bytes(sample), Some(48_212 * 1024));
        assert_eq!(parse_proc_status_vm_rss_bytes("Name:\tBulkHash\n"), None);
    }

    #[test]
    fn current_process_memory_returns_positive_on_supported_desktop() {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        assert!(current_process_memory_bytes().is_some_and(|bytes| bytes > 0));
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn computes_normalized_cpu_usage_percent() {
        // 1 full core busy for 1s on a 4-core machine => 25.0%
        assert_eq!(
            compute_cpu_usage_percent(Duration::from_secs(1), Duration::from_secs(1), 4),
            25.0
        );
        // Clamp above 100%
        assert_eq!(
            compute_cpu_usage_percent(Duration::from_secs(10), Duration::from_secs(1), 4),
            100.0
        );
        // Zero wall window returns 0.0 safely
        assert_eq!(
            compute_cpu_usage_percent(Duration::from_millis(50), Duration::ZERO, 4),
            0.0
        );
    }

    #[test]
    fn current_process_cpu_time_is_available_on_supported_desktop() {
        #[cfg(any(unix, target_os = "windows"))]
        assert!(current_process_cpu_time().is_some());
    }

    #[test]
    #[allow(clippy::float_cmp)]
    fn parses_proc_io_read_bytes_and_computes_throughput() {
        let sample = "rchar: 9000\nwchar: 120\nread_bytes: 52428800\nwrite_bytes: 0\n";
        assert_eq!(parse_proc_io_read_bytes(sample), Some(52_428_800));
        assert_eq!(parse_proc_io_read_bytes("rchar: 123\n"), None);
        assert_eq!(
            compute_bytes_per_second(100_000_000, Duration::from_secs(2)),
            50_000_000.0
        );
        assert_eq!(compute_bytes_per_second(1024, Duration::ZERO), 0.0);
    }
}
