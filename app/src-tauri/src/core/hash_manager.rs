use crate::core::io::bulk_hash_error::BulkHashError;
use crate::core::scan_control::{ScanControl, ScanProgressPhase};
use crate::core::structs::{
    file_info::FileInfo,
    file_metadata::{FileMetadata, system_time_to_utc},
    single_file_hash::SingleFileHash,
};
use md5::Md5;
use rayon::{ThreadPoolBuilder, prelude::*};
use sha2::{Digest, Sha256, Sha512};
use std::fmt;
use std::fs::{self, File};
use std::hash::Hasher;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Instant, SystemTime};
use xxhash_rust::xxh3::{Xxh3, xxh3_64, xxh3_128};
use xxhash_rust::xxh64::{Xxh64, xxh64};

const HASH_BUFFER_SIZE: usize = 256 * 1024;
/// Batch local byte updates per worker before flushing to the shared `ScanControl` atomic to
/// avoid cross-core cacheline bouncing during high-throughput `NVMe` hashing (BLAKE3 / XXH3).
const BYTES_FLUSH_THRESHOLD: u64 = 1024 * 1024;
const XXHASH64_SEED: u64 = 0;

pub(crate) struct DiscoveredFile {
    pub(crate) path: PathBuf,
    pub(crate) size: u64,
    pub(crate) modified: Option<SystemTime>,
}

#[derive(Clone, Copy)]
enum ExecutionControl<'a> {
    None,
    CancelOnly(&'a AtomicBool),
    Full(&'a ScanControl),
}

impl ExecutionControl<'_> {
    #[inline]
    fn is_cancelled(self) -> bool {
        match self {
            Self::None => false,
            Self::CancelOnly(flag) => flag.load(Ordering::Acquire),
            Self::Full(control) => control.is_cancelled(),
        }
    }

    #[inline]
    fn checkpoint(self) -> Result<(), BulkHashError> {
        match self {
            Self::None => Ok(()),
            Self::CancelOnly(flag) => {
                if flag.load(Ordering::Acquire) {
                    Err(BulkHashError::ScanCancelled)
                } else {
                    Ok(())
                }
            }
            Self::Full(control) => control.checkpoint(),
        }
    }
    #[inline]
    fn record_bytes(self, bytes: u64) {
        if let Self::Full(control) = self {
            control.add_bytes_hashed(bytes);
        }
    }

    #[inline]
    fn record_bytes_skipped(self, bytes: u64) {
        if let Self::Full(control) = self {
            control.add_bytes_skipped(bytes);
        }
    }

    #[inline]
    fn record_file_completed(self) {
        if let Self::Full(control) = self {
            control.inc_files_completed();
        }
    }

    #[inline]
    fn record_file_failed(self) {
        if let Self::Full(control) = self {
            control.inc_files_completed();
            control.inc_files_failed();
        }
    }

    #[inline]
    fn maybe_sample_current_file(self, path: &str) {
        if let Self::Full(control) = self
            && control.wants_current_file_sample()
        {
            control.try_set_current_file(path);
        }
    }
}

pub struct HashManager {
    files_counted: usize,
    bytes_hashed: u64,
    algorithm: HashAlgorithm,
    buffer: Vec<u8>,
    thread_pool: Option<(usize, rayon::ThreadPool)>,
    backup_semantics: bool,
}

#[derive(
    Debug, Default, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum HashAlgorithm {
    Sha256,
    Sha512,
    #[default]
    Blake3,
    Md5,
    XxHash64,
    XxHash3,
    XxHash128,
}

impl HashManager {
    pub fn new(algorithm: HashAlgorithm) -> Self {
        Self {
            files_counted: 0,
            bytes_hashed: 0,
            algorithm,
            buffer: vec![0u8; HASH_BUFFER_SIZE],
            thread_pool: None,
            backup_semantics: false,
        }
    }

    /// Enables or disables Win32 `FILE_FLAG_BACKUP_SEMANTICS` when opening files for hashing
    /// (used by the elevated Windows read-only scan worker after enabling `SeBackupPrivilege`).
    /// Has no effect on non-Windows platforms.
    pub const fn set_backup_semantics(&mut self, enabled: bool) {
        self.backup_semantics = enabled;
    }

    /// Builder variant of [`Self::set_backup_semantics`].
    pub const fn with_backup_semantics(mut self, enabled: bool) -> Self {
        self.backup_semantics = enabled;
        self
    }

    fn ensure_thread_pool(
        &mut self,
        requested_threads: Option<usize>,
    ) -> Result<&rayon::ThreadPool, BulkHashError> {
        let desired = requested_threads
            .filter(|&count| count > 0)
            .unwrap_or_else(|| rayon::current_num_threads().max(1));

        let needs_rebuild = self
            .thread_pool
            .as_ref()
            .is_none_or(|(cached_threads, _)| *cached_threads != desired);

        if needs_rebuild {
            let pool = ThreadPoolBuilder::new().num_threads(desired).build()?;
            self.thread_pool = Some((desired, pool));
        }

        Ok(&self
            .thread_pool
            .as_ref()
            .expect("thread pool initialized above")
            .1)
    }

    pub fn get_hash_code(&mut self, path: impl AsRef<Path>) -> Result<String, BulkHashError> {
        self.get_hash_code_internal(path.as_ref(), ExecutionControl::None)
    }

    pub fn get_hash_code_cancellable(
        &mut self,
        path: impl AsRef<Path>,
        cancel_flag: &AtomicBool,
    ) -> Result<String, BulkHashError> {
        self.get_hash_code_internal(path.as_ref(), ExecutionControl::CancelOnly(cancel_flag))
    }

    pub fn get_hash_code_controlled(
        &mut self,
        path: impl AsRef<Path>,
        control: &ScanControl,
    ) -> Result<String, BulkHashError> {
        self.get_hash_code_internal(path.as_ref(), ExecutionControl::Full(control))
    }

    pub fn hash_file_info_controlled(
        &mut self,
        path: impl AsRef<Path>,
        control: &ScanControl,
    ) -> Result<FileInfo, BulkHashError> {
        let path_ref = path.as_ref();
        let path_display = path_ref.to_string_lossy().into_owned();
        let exec_control = ExecutionControl::Full(control);

        let info = hash_file_info_with_buffer(
            self.algorithm,
            &mut self.buffer,
            path_ref,
            path_display,
            exec_control,
            self.backup_semantics,
        )?;
        if exec_control.is_cancelled() {
            return Err(BulkHashError::ScanCancelled);
        }

        if info.get_result().is_ok() {
            self.files_counted = self.files_counted.saturating_add(1);
            if let Some(size) = info.get_size() {
                self.bytes_hashed = self.bytes_hashed.saturating_add(size);
            }
        }
        Ok(info)
    }

    fn get_hash_code_internal(
        &mut self,
        path_ref: &Path,
        control: ExecutionControl<'_>,
    ) -> Result<String, BulkHashError> {
        control.checkpoint()?;

        let path_display = path_ref.to_string_lossy().into_owned();
        let (hash, file_meta) = hash_file_with_buffer(
            self.algorithm,
            &mut self.buffer,
            path_ref,
            &path_display,
            control,
            false,
            self.backup_semantics,
        )?;
        if control.is_cancelled() {
            return Err(BulkHashError::ScanCancelled);
        }
        self.files_counted = self.files_counted.saturating_add(1);
        if let Some(size) = file_meta.size() {
            self.bytes_hashed = self.bytes_hashed.saturating_add(size);
        }
        Ok(hash)
    }

    pub(crate) fn hash_single_file_controlled_with_pause(
        &mut self,
        path: &Path,
        control: &ScanControl,
    ) -> Result<(SingleFileHash, std::time::Duration), BulkHashError> {
        self.hash_single_file_internal(path, ExecutionControl::Full(control))
    }

    pub fn hash_single_file(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<SingleFileHash, BulkHashError> {
        self.hash_single_file_internal(path.as_ref(), ExecutionControl::None)
            .map(|(res, _)| res)
    }

    pub fn hash_single_file_cancellable(
        &mut self,
        path: impl AsRef<Path>,
        cancel_flag: &AtomicBool,
    ) -> Result<SingleFileHash, BulkHashError> {
        self.hash_single_file_internal(path.as_ref(), ExecutionControl::CancelOnly(cancel_flag))
            .map(|(res, _)| res)
    }

    pub fn hash_single_file_controlled(
        &mut self,
        path: impl AsRef<Path>,
        control: &ScanControl,
    ) -> Result<SingleFileHash, BulkHashError> {
        self.hash_single_file_internal(path.as_ref(), ExecutionControl::Full(control))
            .map(|(res, _)| res)
    }

    fn hash_single_file_internal(
        &mut self,
        path_ref: &Path,
        control: ExecutionControl<'_>,
    ) -> Result<(SingleFileHash, std::time::Duration), BulkHashError> {
        let timer = match control {
            ExecutionControl::Full(ctrl) => {
                ctrl.set_effective_algorithm(self.algorithm);
                ctrl.set_files_discovered(1);
                Some(ctrl.start_timer())
            }
            ExecutionControl::None | ExecutionControl::CancelOnly(_) => None,
        };
        let start_time = Instant::now();
        control.checkpoint()?;

        let path_display = path_ref.to_string_lossy().into_owned();
        let (hash, file_meta) = hash_file_with_buffer(
            self.algorithm,
            &mut self.buffer,
            path_ref,
            &path_display,
            control,
            true,
            self.backup_semantics,
        )?;
        if control.is_cancelled() {
            return Err(BulkHashError::ScanCancelled);
        }
        let file_size = file_meta.size().unwrap_or(0);
        self.files_counted = self.files_counted.saturating_add(1);
        self.bytes_hashed = self.bytes_hashed.saturating_add(file_size);
        let (hash_time, paused_time) = match (control, timer) {
            (ExecutionControl::Full(ctrl), Some(t)) => t.finish(ctrl),
            _ => (start_time.elapsed(), std::time::Duration::ZERO),
        };

        let file_name = path_ref
            .file_name()
            .map_or_else(|| path_display.clone(), |name| name.to_string_lossy().into_owned());

        let mut single = SingleFileHash::new(
            path_display,
            file_name,
            hash,
            self.algorithm,
            file_size,
            hash_time,
        );
        if let Some(modified_utc) = file_meta.modified_utc() {
            single = single.with_modified_utc(modified_utc);
        }

        Ok((single, paused_time))
    }

    pub fn hash_files<P>(&mut self, paths: &[P]) -> Vec<FileInfo>
    where
        P: AsRef<Path> + Sync,
    {
        if paths.is_empty() {
            return Vec::new();
        }

        if paths.len() == 1 {
            return self
                .hash_files_sequential(paths, ExecutionControl::None)
                .unwrap_or_default();
        }

        let algorithm = self.algorithm;
        let backup_semantics = self.backup_semantics;
        let results = match self.ensure_thread_pool(None) {
            Ok(pool) => pool.install(|| hash_paths_parallel(algorithm, paths, backup_semantics)),
            Err(_) => hash_paths_parallel(algorithm, paths, backup_semantics),
        };
        self.record_hashed_results(&results);
        results
    }

    pub fn hash_files_cancellable<P>(
        &mut self,
        paths: &[P],
        cancel_flag: &AtomicBool,
    ) -> Result<Vec<FileInfo>, BulkHashError>
    where
        P: AsRef<Path> + Sync,
    {
        self.hash_files_with_threads_internal(
            paths,
            None,
            ExecutionControl::CancelOnly(cancel_flag),
        )
    }

    pub fn hash_files_controlled<P>(
        &mut self,
        paths: &[P],
        control: &ScanControl,
    ) -> Result<Vec<FileInfo>, BulkHashError>
    where
        P: AsRef<Path> + Sync,
    {
        self.hash_files_with_threads_internal(paths, None, ExecutionControl::Full(control))
    }

    pub fn hash_files_with_threads<P>(
        &mut self,
        paths: &[P],
        thread_count: Option<usize>,
    ) -> Result<Vec<FileInfo>, BulkHashError>
    where
        P: AsRef<Path> + Sync,
    {
        self.hash_files_with_threads_internal(paths, thread_count, ExecutionControl::None)
    }

    pub fn hash_files_with_threads_cancellable<P>(
        &mut self,
        paths: &[P],
        thread_count: Option<usize>,
        cancel_flag: &AtomicBool,
    ) -> Result<Vec<FileInfo>, BulkHashError>
    where
        P: AsRef<Path> + Sync,
    {
        self.hash_files_with_threads_internal(
            paths,
            thread_count,
            ExecutionControl::CancelOnly(cancel_flag),
        )
    }

    pub fn hash_files_with_threads_controlled<P>(
        &mut self,
        paths: &[P],
        thread_count: Option<usize>,
        control: &ScanControl,
    ) -> Result<Vec<FileInfo>, BulkHashError>
    where
        P: AsRef<Path> + Sync,
    {
        self.hash_files_with_threads_internal(paths, thread_count, ExecutionControl::Full(control))
    }

    pub(crate) fn hash_discovered_files_controlled(
        &mut self,
        files: &[DiscoveredFile],
        thread_count: Option<usize>,
        control: &ScanControl,
    ) -> Result<Vec<FileInfo>, BulkHashError> {
        let exec_control = ExecutionControl::Full(control);
        exec_control.checkpoint()?;

        if files.is_empty() {
            return Ok(Vec::new());
        }

        let normalized_threads = thread_count.filter(|&count| count > 0);
        if files.len() == 1 || normalized_threads == Some(1) {
            return self.hash_discovered_sequential(files, exec_control);
        }

        let algorithm = self.algorithm;
        let backup_semantics = self.backup_semantics;
        let pool = self.ensure_thread_pool(normalized_threads)?;
        let results = pool.install(|| {
            hash_discovered_parallel_controlled(algorithm, files, exec_control, backup_semantics)
        })?;

        if exec_control.is_cancelled() {
            return Err(BulkHashError::ScanCancelled);
        }

        self.record_hashed_results(&results);
        Ok(results)
    }

    fn hash_discovered_sequential(
        &mut self,
        files: &[DiscoveredFile],
        control: ExecutionControl<'_>,
    ) -> Result<Vec<FileInfo>, BulkHashError> {
        let mut results = Vec::with_capacity(files.len());

        for file in files {
            control.checkpoint()?;
            let info = hash_discovered_file_with_buffer(
                self.algorithm,
                &mut self.buffer,
                file,
                control,
                self.backup_semantics,
            )?;
            results.push(info);
        }

        if control.is_cancelled() {
            return Err(BulkHashError::ScanCancelled);
        }

        self.record_hashed_results(&results);
        Ok(results)
    }

    fn hash_files_with_threads_internal<P>(
        &mut self,
        paths: &[P],
        thread_count: Option<usize>,
        control: ExecutionControl<'_>,
    ) -> Result<Vec<FileInfo>, BulkHashError>
    where
        P: AsRef<Path> + Sync,
    {
        control.checkpoint()?;

        if paths.is_empty() {
            return Ok(Vec::new());
        }

        let normalized_threads = thread_count.filter(|&count| count > 0);
        if paths.len() == 1 || normalized_threads == Some(1) {
            return self.hash_files_sequential(paths, control);
        }

        let algorithm = self.algorithm;
        let backup_semantics = self.backup_semantics;
        let pool = self.ensure_thread_pool(normalized_threads)?;
        let results = pool.install(|| match control {
            ExecutionControl::None => Ok(hash_paths_parallel(algorithm, paths, backup_semantics)),
            ExecutionControl::CancelOnly(_) | ExecutionControl::Full(_) => {
                hash_paths_parallel_controlled(algorithm, paths, control, backup_semantics)
            }
        })?;

        if control.is_cancelled() {
            return Err(BulkHashError::ScanCancelled);
        }

        self.record_hashed_results(&results);
        Ok(results)
    }

    fn hash_files_sequential<P>(
        &mut self,
        paths: &[P],
        control: ExecutionControl<'_>,
    ) -> Result<Vec<FileInfo>, BulkHashError>
    where
        P: AsRef<Path>,
    {
        let mut results = Vec::with_capacity(paths.len());

        for path in paths {
            control.checkpoint()?;

            let path_ref = path.as_ref();
            let path_display = path_ref.to_string_lossy().into_owned();
            let info = hash_file_info_with_buffer(
                self.algorithm,
                &mut self.buffer,
                path_ref,
                path_display,
                control,
                self.backup_semantics,
            )?;
            results.push(info);
        }

        if control.is_cancelled() {
            return Err(BulkHashError::ScanCancelled);
        }

        self.record_hashed_results(&results);
        Ok(results)
    }

    fn record_hashed_results(&mut self, results: &[FileInfo]) {
        let mut succeeded = 0usize;
        let mut bytes = 0u64;
        for info in results {
            if info.get_result().is_ok() {
                succeeded = succeeded.saturating_add(1);
                if let Some(size) = info.get_size() {
                    bytes = bytes.saturating_add(size);
                }
            }
        }
        self.files_counted = self.files_counted.saturating_add(succeeded);
        self.bytes_hashed = self.bytes_hashed.saturating_add(bytes);
    }

    #[must_use]
    pub const fn get_files_counted(&self) -> usize {
        self.files_counted
    }

    #[must_use]
    pub const fn get_bytes_hashed(&self) -> u64 {
        self.bytes_hashed
    }

    #[must_use]
    pub const fn get_algorithm(&self) -> HashAlgorithm {
        self.algorithm
    }

    pub fn set_algorithm(&mut self, algorithm: HashAlgorithm) {
        self.algorithm = algorithm;
    }

    pub fn reset_counter(&mut self) {
        self.files_counted = 0;
        self.bytes_hashed = 0;
    }
}

fn run_dynamic_work_queue<T, F>(
    items: &[T],
    control: ExecutionControl<'_>,
    hash_item: F,
) -> Result<Vec<FileInfo>, BulkHashError>
where
    T: Sync,
    F: Fn(&mut [u8], &T) -> Result<FileInfo, BulkHashError> + Sync,
{
    let len = items.len();
    if len == 0 {
        return Ok(Vec::new());
    }

    let worker_count = rayon::current_num_threads().min(len).max(1);
    let per_worker_cap = len.div_ceil(worker_count);
    let next_idx = AtomicUsize::new(0);

    // Spawn one stealable worker task per pool thread; each worker lazily allocates a single
    // reusable 256 KiB read buffer and pulls the next available index dynamically so LPT
    // largest-first scheduling actually keeps every core busy on mixed file sizes.
    let worker_chunks: Vec<Vec<(usize, FileInfo)>> = (0..worker_count)
        .into_par_iter()
        .with_max_len(1)
        .map(|_| {
            let mut buffer: Option<Vec<u8>> = None;
            let mut local = Vec::with_capacity(per_worker_cap);
            loop {
                control.checkpoint()?;
                let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(idx) else {
                    break;
                };
                let buf = buffer.get_or_insert_with(|| vec![0u8; HASH_BUFFER_SIZE]);
                let info = hash_item(buf, item)?;
                local.push((idx, info));
            }
            Ok(local)
        })
        .collect::<Result<Vec<_>, BulkHashError>>()?;

    let mut ordered: Vec<Option<FileInfo>> = Vec::with_capacity(len);
    ordered.resize_with(len, || None);
    for chunk in worker_chunks {
        for (idx, info) in chunk {
            if let Some(slot) = ordered.get_mut(idx) {
                *slot = Some(info);
            }
        }
    }

    let mut results = Vec::with_capacity(len);
    for item in ordered.into_iter().flatten() {
        results.push(item);
    }
    Ok(results)
}

fn hash_paths_parallel<P>(
    algorithm: HashAlgorithm,
    paths: &[P],
    backup_semantics: bool,
) -> Vec<FileInfo>
where
    P: AsRef<Path> + Sync,
{
    run_dynamic_work_queue(paths, ExecutionControl::None, |buffer, path| {
        let path_ref = path.as_ref();
        let path_display = path_ref.to_string_lossy().into_owned();
        hash_file_info_with_buffer(
            algorithm,
            buffer,
            path_ref,
            path_display,
            ExecutionControl::None,
            backup_semantics,
        )
    })
    .unwrap_or_default()
}

fn hash_paths_parallel_controlled<P>(
    algorithm: HashAlgorithm,
    paths: &[P],
    control: ExecutionControl<'_>,
    backup_semantics: bool,
) -> Result<Vec<FileInfo>, BulkHashError>
where
    P: AsRef<Path> + Sync,
{
    run_dynamic_work_queue(paths, control, |buffer, path| {
        let path_ref = path.as_ref();
        let path_display = path_ref.to_string_lossy().into_owned();
        hash_file_info_with_buffer(
            algorithm,
            buffer,
            path_ref,
            path_display,
            control,
            backup_semantics,
        )
    })
}

fn hash_discovered_parallel_controlled(
    algorithm: HashAlgorithm,
    files: &[DiscoveredFile],
    control: ExecutionControl<'_>,
    backup_semantics: bool,
) -> Result<Vec<FileInfo>, BulkHashError> {
    run_dynamic_work_queue(files, control, |buffer, file| {
        hash_discovered_file_with_buffer(algorithm, buffer, file, control, backup_semantics)
    })
}

/// Windows reparse-tag bit 29 (`IsReparseTagNameSurrogate` in `winnt.h`): set on reparse points
/// that represent another named entity in the namespace (symlinks, mount points / junctions, WSL
/// symlinks, container links, tombstones, etc.).
#[cfg(any(windows, test))]
pub(crate) const WINDOWS_REPARSE_TAG_NAME_SURROGATE_BIT: u32 = 0x2000_0000;

/// Non-surrogate Windows reparse tags that represent special non-file objects (execution aliases,
/// sockets, WSL special nodes) rather than transparent readable regular files.
#[cfg(any(windows, test))]
pub(crate) const WINDOWS_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;
#[cfg(any(windows, test))]
pub(crate) const WINDOWS_REPARSE_TAG_UNHANDLED: u32 = 0x8000_0020;
#[cfg(any(windows, test))]
pub(crate) const WINDOWS_REPARSE_TAG_AF_UNIX: u32 = 0x8000_0023;
#[cfg(any(windows, test))]
pub(crate) const WINDOWS_REPARSE_TAG_LX_FIFO: u32 = 0x8000_0024;
#[cfg(any(windows, test))]
pub(crate) const WINDOWS_REPARSE_TAG_LX_CHR: u32 = 0x8000_0025;
#[cfg(any(windows, test))]
pub(crate) const WINDOWS_REPARSE_TAG_LX_BLK: u32 = 0x8000_0026;

#[cfg(any(windows, test))]
pub(crate) const fn is_windows_name_surrogate_reparse_tag(tag: u32) -> bool {
    (tag & WINDOWS_REPARSE_TAG_NAME_SURROGATE_BIT) != 0
}

#[cfg(any(windows, test))]
pub(crate) const fn is_windows_non_readable_file_reparse_tag(tag: u32) -> bool {
    tag == 0
        || is_windows_name_surrogate_reparse_tag(tag)
        || matches!(
            tag,
            WINDOWS_REPARSE_TAG_APPEXECLINK
                | WINDOWS_REPARSE_TAG_UNHANDLED
                | WINDOWS_REPARSE_TAG_AF_UNIX
                | WINDOWS_REPARSE_TAG_LX_FIFO
                | WINDOWS_REPARSE_TAG_LX_CHR
                | WINDOWS_REPARSE_TAG_LX_BLK
        )
}

#[cfg(windows)]
pub(crate) fn windows_handle_attribute_tag(
    file: &File,
) -> io::Result<windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_TAG_INFO> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_TAG_INFO, FileAttributeTagInfo, GetFileInformationByHandleEx,
    };

    let mut info = FILE_ATTRIBUTE_TAG_INFO::default();
    let info_size = u32::try_from(std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>())
        .expect("FILE_ATTRIBUTE_TAG_INFO size fits in u32");
    // SAFETY: `file` is a valid open Windows handle and `info` has exact size `info_size`.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileAttributeTagInfo,
            (&raw mut info).cast(),
            info_size,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

#[cfg(windows)]
pub(crate) fn windows_file_identity(file: &File) -> io::Result<Option<(u32, u32, u32)>> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` is a valid open Windows file handle.
    let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwVolumeSerialNumber == 0 && info.nFileIndexHigh == 0 && info.nFileIndexLow == 0 {
        return Ok(None);
    }
    Ok(Some((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    )))
}

pub(crate) fn open_regular_file(
    path_ref: &Path,
    path_display: &str,
    follow_symlinks: bool,
) -> Result<(File, fs::Metadata), BulkHashError> {
    open_regular_file_with_options(path_ref, path_display, follow_symlinks, false)
}

fn open_regular_file_with_options(
    path_ref: &Path,
    path_display: &str,
    follow_symlinks: bool,
    backup_semantics: bool,
) -> Result<(File, fs::Metadata), BulkHashError> {
    #[cfg(not(windows))]
    let _ = backup_semantics;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;

        let mut flags = libc::O_NONBLOCK;
        if !follow_symlinks {
            flags |= libc::O_NOFOLLOW;
        }

        let file = match fs::OpenOptions::new()
            .read(true)
            .custom_flags(flags)
            .open(path_ref)
        {
            Ok(file) => file,
            Err(err) => {
                if !follow_symlinks && err.raw_os_error() == Some(libc::ELOOP) {
                    return Err(BulkHashError::NotAFile(path_display.to_owned()));
                }
                if err.kind() == io::ErrorKind::PermissionDenied
                    || err.raw_os_error() == Some(libc::EISDIR)
                {
                    let probe = if follow_symlinks {
                        fs::metadata(path_ref)
                    } else {
                        fs::symlink_metadata(path_ref)
                    };
                    if probe.is_ok_and(|meta| {
                        (!follow_symlinks && meta.is_symlink()) || !meta.file_type().is_file()
                    }) {
                        return Err(BulkHashError::NotAFile(path_display.to_owned()));
                    }
                }
                return Err(BulkHashError::from_io(err, path_display));
            }
        };

        let open_meta = file
            .metadata()
            .map_err(|err| BulkHashError::from_io(err, path_display))?;
        if !open_meta.file_type().is_file() {
            return Err(BulkHashError::NotAFile(path_display.to_owned()));
        }

        let fd = file.as_raw_fd();
        // SAFETY: `fd` is a valid, open file descriptor owned by `file`.
        unsafe {
            let current_flags = libc::fcntl(fd, libc::F_GETFL);
            if current_flags >= 0 && (current_flags & libc::O_NONBLOCK) != 0 {
                let _ = libc::fcntl(fd, libc::F_SETFL, current_flags & !libc::O_NONBLOCK);
            }
        }

        Ok((file, open_meta))
    }

    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT,
        };

        let mut flags = 0u32;
        if !follow_symlinks {
            flags |= FILE_FLAG_OPEN_REPARSE_POINT;
        }
        if backup_semantics {
            flags |= FILE_FLAG_BACKUP_SEMANTICS;
        }

        let mut options = fs::OpenOptions::new();
        options.read(true);
        if flags != 0 {
            options.custom_flags(flags);
        }

        let file = match options.open(path_ref) {
            Ok(file) => file,
            Err(err) => {
                if err.kind() == io::ErrorKind::PermissionDenied {
                    let probe = if follow_symlinks {
                        fs::metadata(path_ref)
                    } else {
                        fs::symlink_metadata(path_ref)
                    };
                    if probe.is_ok_and(|meta| {
                        (!follow_symlinks && meta.is_symlink()) || !meta.file_type().is_file()
                    }) {
                        return Err(BulkHashError::NotAFile(path_display.to_owned()));
                    }
                }
                return Err(BulkHashError::from_io(err, path_display));
            }
        };

        let open_meta = file
            .metadata()
            .map_err(|err| BulkHashError::from_io(err, path_display))?;
        if !follow_symlinks && (open_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            let tag_info = windows_handle_attribute_tag(&file)
                .map_err(|err| BulkHashError::from_io(err, path_display))?;
            if (tag_info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) != 0
                || is_windows_non_readable_file_reparse_tag(tag_info.ReparseTag)
            {
                return Err(BulkHashError::NotAFile(path_display.to_owned()));
            }

            // Transparent data-filter reparse points (WOF/CompactOS, NTFS Dedup, OneDrive / Cloud
            // Filter) must be opened without `FILE_FLAG_OPEN_REPARSE_POINT` so Windows invokes the
            // filter driver when reading file contents. Keep the initial handle open and verify
            // identical NTFS file identity across both handles to prevent symlink swap TOCTOU.
            let initial_id = windows_file_identity(&file)
                .map_err(|err| BulkHashError::from_io(err, path_display))?
                .ok_or_else(|| BulkHashError::NotAFile(path_display.to_owned()))?;

            let mut resolved_options = fs::OpenOptions::new();
            resolved_options.read(true);
            if backup_semantics {
                resolved_options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
            }
            let resolved_file = resolved_options
                .open(path_ref)
                .map_err(|err| BulkHashError::from_io(err, path_display))?;
            let resolved_id = windows_file_identity(&resolved_file)
                .map_err(|err| BulkHashError::from_io(err, path_display))?;
            let resolved_meta = resolved_file
                .metadata()
                .map_err(|err| BulkHashError::from_io(err, path_display))?;
            if resolved_id != Some(initial_id) || !resolved_meta.file_type().is_file() {
                return Err(BulkHashError::NotAFile(path_display.to_owned()));
            }
            return Ok((resolved_file, resolved_meta));
        }
        if !open_meta.file_type().is_file() {
            return Err(BulkHashError::NotAFile(path_display.to_owned()));
        }
        Ok((file, open_meta))
    }

    #[cfg(not(any(unix, windows)))]
    {
        let meta = if follow_symlinks {
            fs::metadata(path_ref)
        } else {
            fs::symlink_metadata(path_ref)
        }
        .map_err(|err| BulkHashError::from_io(err, path_display))?;

        if (!follow_symlinks && meta.is_symlink()) || !meta.file_type().is_file() {
            return Err(BulkHashError::NotAFile(path_display.to_owned()));
        }

        let file = File::open(path_ref).map_err(|err| BulkHashError::from_io(err, path_display))?;
        let open_meta = file
            .metadata()
            .map_err(|err| BulkHashError::from_io(err, path_display))?;
        if !open_meta.file_type().is_file() {
            return Err(BulkHashError::NotAFile(path_display.to_owned()));
        }
        Ok((file, open_meta))
    }
}

fn hash_discovered_file_with_buffer(
    algorithm: HashAlgorithm,
    buffer: &mut [u8],
    discovered: &DiscoveredFile,
    control: ExecutionControl<'_>,
    backup_semantics: bool,
) -> Result<FileInfo, BulkHashError> {
    control.checkpoint()?;

    let path_ref = discovered.path.as_path();
    let path_display = path_ref.to_string_lossy().into_owned();
    control.maybe_sample_current_file(&path_display);

    let (mut file, open_meta) =
        match open_regular_file_with_options(path_ref, &path_display, false, backup_semantics) {
        Ok(opened) => opened,
        Err(err) => {
            control.record_file_failed();
            control.record_bytes_skipped(discovered.size);
            let fallback_meta = match &err {
                BulkHashError::FileNotFound(_) | BulkHashError::NotAFile(_) => {
                    FileMetadata::empty()
                }
                _ => FileMetadata::new(
                    Some(discovered.size),
                    discovered.modified.and_then(system_time_to_utc),
                ),
            };
            return Ok(FileInfo::with_metadata(path_display, Err(err), fallback_meta));
        }
    };

    let base_metadata = FileMetadata::from_fs_metadata(&open_meta);

    match hash_open_file_with_buffer(algorithm, buffer, &mut file, &path_display, control) {
        Ok((hash, actual_bytes)) => {
            control.record_file_completed();
            control.record_bytes_skipped(discovered.size.saturating_sub(actual_bytes));
            let final_meta = base_metadata.with_size(actual_bytes);
            Ok(FileInfo::with_metadata(path_display, Ok(hash), final_meta))
        }
        Err((BulkHashError::ScanCancelled, _)) => Err(BulkHashError::ScanCancelled),
        Err((err, partial_bytes)) => {
            control.record_file_failed();
            control.record_bytes_skipped(discovered.size.saturating_sub(partial_bytes));
            Ok(FileInfo::with_metadata(path_display, Err(err), base_metadata))
        }
    }
}

fn hash_file_info_with_buffer(
    algorithm: HashAlgorithm,
    buffer: &mut [u8],
    path_ref: &Path,
    path_display: String,
    control: ExecutionControl<'_>,
    backup_semantics: bool,
) -> Result<FileInfo, BulkHashError> {
    control.checkpoint()?;
    control.maybe_sample_current_file(&path_display);

    let (mut file, open_meta) =
        match open_regular_file_with_options(path_ref, &path_display, true, backup_semantics) {
        Ok(opened) => opened,
        Err(err) => {
            if let Ok(meta) = fs::symlink_metadata(path_ref)
                && meta.is_file()
            {
                control.record_bytes_skipped(meta.len());
            }
            control.record_file_failed();
            return Ok(FileInfo::new(path_display, Err(err)));
        }
    };

    let expected_size = open_meta.len();
    let base_metadata = FileMetadata::from_fs_metadata(&open_meta);

    match hash_open_file_with_buffer(algorithm, buffer, &mut file, &path_display, control) {
        Ok((hash, actual_bytes)) => {
            control.record_file_completed();
            control.record_bytes_skipped(expected_size.saturating_sub(actual_bytes));
            Ok(FileInfo::with_metadata(
                path_display,
                Ok(hash),
                base_metadata.with_size(actual_bytes),
            ))
        }
        Err((BulkHashError::ScanCancelled, _)) => Err(BulkHashError::ScanCancelled),
        Err((err, partial_bytes)) => {
            control.record_file_failed();
            control.record_bytes_skipped(expected_size.saturating_sub(partial_bytes));
            Ok(FileInfo::with_metadata(path_display, Err(err), base_metadata))
        }
    }
}

fn hash_file_with_buffer(
    algorithm: HashAlgorithm,
    buffer: &mut [u8],
    path_ref: &Path,
    path_display: &str,
    control: ExecutionControl<'_>,
    configure_single_file_progress: bool,
    backup_semantics: bool,
) -> Result<(String, FileMetadata), BulkHashError> {
    control.checkpoint()?;

    let (mut file, open_meta) =
        open_regular_file_with_options(path_ref, path_display, true, backup_semantics)?;
    let expected_size = open_meta.len();
    if configure_single_file_progress && let ExecutionControl::Full(ctrl) = control {
        ctrl.set_bytes_total(expected_size);
        ctrl.set_phase(ScanProgressPhase::Hashing);
        ctrl.set_current_file(path_display);
    } else {
        control.maybe_sample_current_file(path_display);
    }

    let base_metadata = FileMetadata::from_fs_metadata(&open_meta);
    let (hex_string, actual_bytes) =
        match hash_open_file_with_buffer(algorithm, buffer, &mut file, path_display, control) {
            Ok(ok) => ok,
            Err((BulkHashError::ScanCancelled, _)) => return Err(BulkHashError::ScanCancelled),
            Err((err, partial_bytes)) => {
                control.record_file_failed();
                control.record_bytes_skipped(expected_size.saturating_sub(partial_bytes));
                return Err(err);
            }
        };
    control.record_file_completed();
    control.record_bytes_skipped(expected_size.saturating_sub(actual_bytes));
    Ok((hex_string, base_metadata.with_size(actual_bytes)))
}

fn hash_open_file_with_buffer(
    algorithm: HashAlgorithm,
    buffer: &mut [u8],
    file: &mut File,
    path_display: &str,
    control: ExecutionControl<'_>,
) -> Result<(String, u64), (BulkHashError, u64)> {
    let (hex_string, bytes_read) = match algorithm {
        HashAlgorithm::Blake3 => {
            let mut hasher = blake3::Hasher::new();
            let bytes = stream_file_into(buffer, file, path_display, control, |chunk| {
                hasher.update(chunk);
            })?;
            (hasher.finalize().to_hex().to_string(), bytes)
        }
        HashAlgorithm::Sha256 => {
            let mut hasher = Sha256::new();
            let bytes = stream_file_into(buffer, file, path_display, control, |chunk| {
                hasher.update(chunk);
            })?;
            (hex::encode(hasher.finalize()), bytes)
        }
        HashAlgorithm::Sha512 => {
            let mut hasher = Sha512::new();
            let bytes = stream_file_into(buffer, file, path_display, control, |chunk| {
                hasher.update(chunk);
            })?;
            (hex::encode(hasher.finalize()), bytes)
        }
        HashAlgorithm::Md5 => {
            let mut hasher = Md5::new();
            let bytes = stream_file_into(buffer, file, path_display, control, |chunk| {
                hasher.update(chunk);
            })?;
            (hex::encode(hasher.finalize()), bytes)
        }
        HashAlgorithm::XxHash64 => {
            let mut hasher = Xxh64::new(XXHASH64_SEED);
            let bytes = stream_file_into(buffer, file, path_display, control, |chunk| {
                hasher.write(chunk);
            })?;
            (format!("{:016x}", hasher.finish()), bytes)
        }
        HashAlgorithm::XxHash3 => {
            let mut hasher = Xxh3::new();
            let bytes = stream_file_into(buffer, file, path_display, control, |chunk| {
                hasher.update(chunk);
            })?;
            (format!("{:016x}", hasher.digest()), bytes)
        }
        HashAlgorithm::XxHash128 => {
            let mut hasher = Xxh3::new();
            let bytes = stream_file_into(buffer, file, path_display, control, |chunk| {
                hasher.update(chunk);
            })?;
            (format!("{:032x}", hasher.digest128()), bytes)
        }
    };

    Ok((hex_string, bytes_read))
}

fn stream_file_into(
    buffer: &mut [u8],
    file: &mut File,
    path_display: &str,
    control: ExecutionControl<'_>,
    mut update: impl FnMut(&[u8]),
) -> Result<u64, (BulkHashError, u64)> {
    let mut total_bytes = 0u64;
    let mut pending_bytes = 0u64;
    control.maybe_sample_current_file(path_display);

    loop {
        if let Err(err) = control.checkpoint() {
            if pending_bytes > 0 {
                control.record_bytes(pending_bytes);
            }
            return Err((err, total_bytes));
        }

        match file.read(buffer) {
            Ok(0) => {
                if pending_bytes > 0 {
                    control.record_bytes(pending_bytes);
                }
                return Ok(total_bytes);
            }
            Ok(read_bytes) => {
                if let Some(chunk) = buffer.get(..read_bytes) {
                    update(chunk);
                    let chunk_len = chunk.len() as u64;
                    total_bytes = total_bytes.saturating_add(chunk_len);
                    pending_bytes = pending_bytes.saturating_add(chunk_len);
                    if pending_bytes >= BYTES_FLUSH_THRESHOLD {
                        control.record_bytes(pending_bytes);
                        pending_bytes = 0;
                        control.maybe_sample_current_file(path_display);
                    }
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) => {
                if pending_bytes > 0 {
                    control.record_bytes(pending_bytes);
                }
                return Err((BulkHashError::from_io(err, path_display), total_bytes));
            }
        }
    }
}

impl HashAlgorithm {
    pub const ALL: &'static [Self] = &[
        Self::Blake3,
        Self::Sha256,
        Self::Sha512,
        Self::Md5,
        Self::XxHash64,
        Self::XxHash3,
        Self::XxHash128,
    ];

    pub const fn all() -> &'static [Self] {
        Self::ALL
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Blake3 => "BLAKE3",
            Self::Sha256 => "SHA-256",
            Self::Sha512 => "SHA-512",
            Self::Md5 => "MD5",
            Self::XxHash64 => "XXH64",
            Self::XxHash3 => "XXH3-64",
            Self::XxHash128 => "XXH3-128",
        }
    }

    pub const fn is_cryptographic(self) -> bool {
        matches!(self, Self::Blake3 | Self::Sha256 | Self::Sha512)
    }

    pub const fn hex_len(self) -> usize {
        match self {
            Self::XxHash64 | Self::XxHash3 => 16,
            Self::Md5 | Self::XxHash128 => 32,
            Self::Sha256 | Self::Blake3 => 64,
            Self::Sha512 => 128,
        }
    }

    pub fn get_hash_from_bytes(self, bytes: &[u8]) -> String {
        match self {
            Self::Blake3 => blake3::hash(bytes).to_hex().to_string(),
            Self::Sha256 => hex::encode(Sha256::digest(bytes)),
            Self::Sha512 => hex::encode(Sha512::digest(bytes)),
            Self::Md5 => hex::encode(Md5::digest(bytes)),
            Self::XxHash64 => format!("{:016x}", xxh64(bytes, XXHASH64_SEED)),
            Self::XxHash3 => format!("{:016x}", xxh3_64(bytes)),
            Self::XxHash128 => format!("{:032x}", xxh3_128(bytes)),
        }
    }
}

impl fmt::Display for HashAlgorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

impl FromStr for HashAlgorithm {
    type Err = BulkHashError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let normalized: String = s
            .trim()
            .chars()
            .filter(|c| !matches!(c, '-' | '_' | ' '))
            .flat_map(char::to_lowercase)
            .collect();

        match normalized.as_str() {
            "blake3" | "b3" => Ok(Self::Blake3),
            "sha256" => Ok(Self::Sha256),
            "sha512" => Ok(Self::Sha512),
            "md5" => Ok(Self::Md5),
            "xxh64" | "xxhash64" => Ok(Self::XxHash64),
            "xxh3" | "xxh364" | "xxhash3" | "xxhash364" => Ok(Self::XxHash3),
            "xxh128" | "xxh3128" | "xxhash128" | "xxhash3128" | "xxhash" => Ok(Self::XxHash128),
            _ => Err(BulkHashError::UnsupportedAlgorithm(s.trim().to_string())),
        }
    }
}

#[cfg(test)]
mod reparse_tag_tests {
    use super::{
        WINDOWS_REPARSE_TAG_AF_UNIX, WINDOWS_REPARSE_TAG_APPEXECLINK, WINDOWS_REPARSE_TAG_LX_BLK,
        WINDOWS_REPARSE_TAG_LX_CHR, WINDOWS_REPARSE_TAG_LX_FIFO, WINDOWS_REPARSE_TAG_UNHANDLED,
        is_windows_name_surrogate_reparse_tag, is_windows_non_readable_file_reparse_tag,
    };

    #[test]
    fn classifies_windows_reparse_tags_consistently() {
        // Name surrogates (symlinks, junctions/mount points, WSL symlinks)
        for surrogate in [0xA000_0003_u32, 0xA000_000C, 0xA000_001D, 0xA000_0027] {
            assert!(is_windows_name_surrogate_reparse_tag(surrogate));
            assert!(is_windows_non_readable_file_reparse_tag(surrogate));
        }

        // Non-surrogate non-file stubs (AppExecLink, AF_UNIX socket, WSL FIFO/dev, zero/unhandled)
        for non_file in [
            0u32,
            WINDOWS_REPARSE_TAG_APPEXECLINK,
            WINDOWS_REPARSE_TAG_UNHANDLED,
            WINDOWS_REPARSE_TAG_AF_UNIX,
            WINDOWS_REPARSE_TAG_LX_FIFO,
            WINDOWS_REPARSE_TAG_LX_CHR,
            WINDOWS_REPARSE_TAG_LX_BLK,
        ] {
            assert!(!is_windows_name_surrogate_reparse_tag(non_file));
            assert!(is_windows_non_readable_file_reparse_tag(non_file));
        }

        // Transparent data-filter reparse tags (WOF/CompactOS, NTFS Dedup, OneDrive/Cloud Filter)
        for transparent in [
            0x8000_0017_u32, // IO_REPARSE_TAG_WOF
            0x8000_0013,     // IO_REPARSE_TAG_DEDUP
            0x9000_001A,     // IO_REPARSE_TAG_CLOUD
            0x9000_501A,     // IO_REPARSE_TAG_CLOUD_5
            0x8000_0021,     // IO_REPARSE_TAG_ONEDRIVE
            0x8000_001E,     // IO_REPARSE_TAG_STORAGE_SYNC
        ] {
            assert!(!is_windows_name_surrogate_reparse_tag(transparent));
            assert!(!is_windows_non_readable_file_reparse_tag(transparent));
        }
    }
}
