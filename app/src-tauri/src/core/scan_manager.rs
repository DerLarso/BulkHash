use crate::core::hash_manager::{DiscoveredFile, HashAlgorithm, HashManager};
pub use crate::core::hidden_filter::HiddenFileFilter;
pub use crate::core::ignore_list::IgnoreList;
use crate::core::io::bulk_hash_error::BulkHashError;
pub use crate::core::scan_control::{
    ScanCancelToken, ScanControl, ScanControlState, ScanProgressPhase, ScanProgressSnapshot,
};
use crate::core::structs::{file_info::FileInfo, single_file_hash::SingleFileHash};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::ffi::OsStr;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

struct DiscoveredEntries {
    files: Vec<DiscoveredFile>,
    errors: Vec<FileInfo>,
    ignored_count: usize,
    hidden_skipped_count: usize,
}

enum HiddenCheckOutcome {
    Keep(Option<fs::Metadata>),
    Skip,
}

pub struct ScanManager {
    file_list: Vec<FileInfo>,
    hasher: HashManager,
    start_path: String,
    hash_time: Duration,
    paused_time: Duration,
    thread_count: Option<usize>,
    control: ScanControl,
    ignore_list: IgnoreList,
    ignored_count: usize,
    hidden_filter: HiddenFileFilter,
    hidden_skipped_count: usize,
    backup_semantics: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParentExclusionScope {
    None,
    #[cfg(target_os = "linux")]
    LinuxRoot,
    #[cfg(target_os = "linux")]
    LinuxRun,
}

impl ParentExclusionScope {
    fn for_root(root_path: &Path) -> Self {
        #[cfg(target_os = "linux")]
        {
            let canonical =
                fs::canonicalize(root_path).unwrap_or_else(|_| ScanManager::normalize_lexical(root_path));
            if canonical == Path::new("/") {
                return Self::LinuxRoot;
            }
            if canonical == Path::new("/run") {
                return Self::LinuxRun;
            }
            Self::None
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = root_path;
            Self::None
        }
    }

    fn child_scope(self, child_name: &OsStr) -> Self {
        #[cfg(target_os = "linux")]
        {
            if self == Self::LinuxRoot && child_name.as_encoded_bytes() == b"run" {
                return Self::LinuxRun;
            }
            Self::None
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (self, child_name);
            Self::None
        }
    }
}

impl ScanManager {
    pub fn new(algorithm: HashAlgorithm) -> Self {
        Self {
            file_list: Vec::new(),
            hasher: HashManager::new(algorithm),
            start_path: String::new(),
            hash_time: Duration::ZERO,
            paused_time: Duration::ZERO,
            thread_count: None,
            control: ScanControl::new(),
            ignore_list: IgnoreList::new(),
            ignored_count: 0,
            hidden_filter: HiddenFileFilter::include_all(),
            hidden_skipped_count: 0,
            backup_semantics: false,
        }
    }

    /// Enables or disables Win32 `FILE_FLAG_BACKUP_SEMANTICS` for directory enumeration and file
    /// reads on Windows (effective when the elevated scan worker holds `SeBackupPrivilege`).
    /// Has no effect on non-Windows platforms.
    pub const fn with_backup_semantics(mut self, enabled: bool) -> Self {
        self.backup_semantics = enabled;
        self.hasher.set_backup_semantics(enabled);
        self
    }

    /// Mutable setter variant of [`Self::with_backup_semantics`].
    pub const fn set_backup_semantics(&mut self, enabled: bool) {
        self.backup_semantics = enabled;
        self.hasher.set_backup_semantics(enabled);
    }

    pub fn with_thread_count(mut self, thread_count: usize) -> Self {
        self.thread_count = (thread_count > 0).then_some(thread_count);
        self
    }

    pub fn with_control(mut self, control: impl Into<ScanControl>) -> Self {
        self.control = control.into();
        self
    }

    pub fn with_cancel_token(mut self, cancel_token: impl Into<ScanCancelToken>) -> Self {
        self.control.set_cancel_token(cancel_token);
        self
    }

    pub fn with_ignore_list(mut self, ignore_list: IgnoreList) -> Self {
        self.ignore_list = ignore_list;
        self
    }

    /// Configures the scanner with gitignore-style patterns.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::InvalidIgnorePattern`] if any pattern has invalid syntax.
    pub fn with_ignore_patterns<I, S>(mut self, patterns: I) -> Result<Self, BulkHashError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        self.ignore_list = IgnoreList::from_patterns(patterns)?;
        Ok(self)
    }

    #[must_use]
    pub const fn with_hidden_filter(mut self, hidden_filter: HiddenFileFilter) -> Self {
        self.hidden_filter = hidden_filter;
        self
    }

    #[must_use]
    pub const fn with_include_hidden(mut self, include_hidden: bool) -> Self {
        self.hidden_filter = if include_hidden {
            HiddenFileFilter::include_all()
        } else {
            HiddenFileFilter::exclude_all()
        };
        self
    }

    pub fn set_thread_count(&mut self, thread_count: Option<usize>) {
        self.thread_count = thread_count.filter(|&count| count > 0);
    }

    pub fn set_control(&mut self, control: impl Into<ScanControl>) {
        self.control = control.into();
    }

    pub fn set_cancel_token(&mut self, cancel_token: impl Into<ScanCancelToken>) {
        self.control.set_cancel_token(cancel_token);
    }

    pub fn set_ignore_list(&mut self, ignore_list: IgnoreList) {
        self.ignore_list = ignore_list;
    }

    /// Appends a single gitignore-style pattern to this scanner's ignore list.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::InvalidIgnorePattern`] if the pattern has invalid syntax.
    pub fn add_ignore_pattern(&mut self, pattern: impl AsRef<str>) -> Result<(), BulkHashError> {
        self.ignore_list.add_pattern(pattern)
    }

    pub fn clear_ignore_list(&mut self) {
        self.ignore_list.clear();
    }

    pub fn get_ignore_list(&self) -> &IgnoreList {
        &self.ignore_list
    }

    pub fn get_ignore_list_mut(&mut self) -> &mut IgnoreList {
        &mut self.ignore_list
    }

    pub fn get_ignored_count(&self) -> usize {
        self.ignored_count
    }

    pub const fn set_hidden_filter(&mut self, hidden_filter: HiddenFileFilter) {
        self.hidden_filter = hidden_filter;
    }

    pub const fn set_include_hidden(&mut self, include_hidden: bool) {
        self.hidden_filter = if include_hidden {
            HiddenFileFilter::include_all()
        } else {
            HiddenFileFilter::exclude_all()
        };
    }

    #[must_use]
    pub const fn get_hidden_filter(&self) -> HiddenFileFilter {
        self.hidden_filter
    }

    pub const fn get_hidden_filter_mut(&mut self) -> &mut HiddenFileFilter {
        &mut self.hidden_filter
    }

    #[must_use]
    pub const fn includes_hidden(&self) -> bool {
        self.hidden_filter.includes_all()
    }

    #[must_use]
    pub const fn get_hidden_skipped_count(&self) -> usize {
        self.hidden_skipped_count
    }

    pub fn get_control(&self) -> ScanControl {
        self.control.clone()
    }

    pub fn get_cancel_token(&self) -> ScanCancelToken {
        self.control.cancel_token()
    }

    pub fn get_cancel_flag(&self) -> Arc<AtomicBool> {
        self.control.cancel_flag()
    }

    pub fn pause(&self) {
        self.control.pause();
    }

    pub fn resume(&self) {
        self.control.resume();
    }

    pub fn toggle_pause(&self) -> bool {
        self.control.toggle_pause()
    }

    pub fn is_paused(&self) -> bool {
        self.control.is_paused()
    }

    pub fn cancel(&self) {
        self.control.cancel();
    }

    pub fn reset_cancel(&self) {
        self.control.reset_cancel();
    }

    pub fn reset_control(&self) {
        self.control.reset();
    }

    pub fn is_cancelled(&self) -> bool {
        self.control.is_cancelled()
    }

    pub fn get_control_state(&self) -> ScanControlState {
        self.control.state()
    }

    pub fn get_thread_count(&self) -> Option<usize> {
        self.thread_count
    }

    pub fn effective_thread_count(&self) -> usize {
        self.thread_count.unwrap_or_else(rayon::current_num_threads)
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn start_hash(&mut self, path: String) -> Result<(), BulkHashError> {
        self.start_hash_path(Path::new(&path))
    }

    pub fn start_hash_path(&mut self, path: impl AsRef<Path>) -> Result<(), BulkHashError> {
        let root_path = path.as_ref();
        let path_display = root_path.to_string_lossy().into_owned();
        self.reset_state(&path_display);
        self.control.reset_progress();
        self.control
            .set_effective_algorithm(self.hasher.get_algorithm());

        let timer = self.control.start_timer();
        self.control.checkpoint()?;

        let root_metadata = Self::resolve_root_metadata(
            root_path,
            &path_display,
            self.backup_semantics,
            &self.control,
        )?;

        self.control.checkpoint()?;

        if Self::is_excluded_system_path(root_path) {
            let (active_time, paused_time) = timer.finish(&self.control);
            self.hash_time = active_time;
            self.paused_time = paused_time;
            return Ok(());
        }

        if root_metadata.is_file() {
            let os_name = root_path.file_name();
            let hidden_excluded = self.hidden_filter.is_active()
                && os_name.is_some_and(|name| {
                    self.hidden_filter
                        .matches_entry(name, Some(&root_metadata))
                });

            if hidden_excluded {
                self.hidden_skipped_count = self.hidden_skipped_count.saturating_add(1);
            } else {
                let file_ignored = !self.ignore_list.is_empty()
                    && os_name.map(OsStr::to_string_lossy).is_some_and(|name| {
                        self.ignore_list.matches_child(&[], name.as_ref(), false)
                    });

                if file_ignored {
                    self.ignored_count = self.ignored_count.saturating_add(1);
                } else {
                    self.control.set_files_discovered(1);
                    self.control.set_bytes_total(root_metadata.len());
                    self.control.set_phase(ScanProgressPhase::Hashing);
                    self.control.set_current_file(&path_display);
                    let info = self.compute_file_info(root_path)?;
                    self.file_list.push(info);
                }
            }
        } else if root_metadata.is_dir() {
            let mut discovered = self.discover_directory_entries(root_path, &path_display)?;

            self.control.checkpoint()?;
            self.control.set_files_discovered(
                discovered.files.len().saturating_add(discovered.errors.len()),
            );
            self.control.set_phase(ScanProgressPhase::Hashing);

            // Schedule larger files first (LPT) so worker threads finish closer together.
            discovered
                .files
                .sort_unstable_by_key(|file| Reverse(file.size));

            let hashed_files = self.hasher.hash_discovered_files_controlled(
                &discovered.files,
                self.thread_count,
                &self.control,
            )?;

            self.ignored_count = discovered.ignored_count;
            self.hidden_skipped_count = discovered.hidden_skipped_count;
            self.file_list
                .reserve(discovered.errors.len().saturating_add(hashed_files.len()));
            self.file_list.extend(discovered.errors);
            self.file_list.extend(hashed_files);
        } else {
            return Err(BulkHashError::NotAFile(path_display));
        }

        let (active_time, paused_time) = timer.finish(&self.control);
        self.hash_time = active_time;
        self.paused_time = paused_time;
        Ok(())
    }

    pub fn hash_files<P>(&mut self, paths: &[P]) -> Result<(), BulkHashError>
    where
        P: AsRef<Path> + Sync,
    {
        let common_base = Self::common_ancestor_dir(paths);
        let start_str = common_base
            .as_ref()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        self.reset_state(&start_str);
        self.control.reset_progress();
        self.control
            .set_effective_algorithm(self.hasher.get_algorithm());

        let timer = self.control.start_timer();
        self.control.checkpoint()?;

        let has_ignore_rules = !self.ignore_list.is_empty();
        let has_hidden_filter = self.hidden_filter.is_active();

        let sum_regular_file_bytes = |list: &[&Path]| -> u64 {
            list.iter()
                .filter_map(|p| fs::metadata(p).ok().filter(fs::Metadata::is_file))
                .fold(0u64, |acc, meta| acc.saturating_add(meta.len()))
        };

        if !has_ignore_rules && !has_hidden_filter {
            let has_excluded_system = paths
                .iter()
                .any(|path| Self::is_excluded_system_path(path.as_ref()));
            if has_excluded_system {
                let filtered_paths: Vec<&Path> = paths
                    .iter()
                    .map(AsRef::as_ref)
                    .filter(|path| !Self::is_excluded_system_path(path))
                    .collect();
                self.control.set_files_discovered(filtered_paths.len());
                self.control
                    .set_bytes_total(sum_regular_file_bytes(&filtered_paths));
                self.control.set_phase(ScanProgressPhase::Hashing);
                self.file_list = self.hasher.hash_files_with_threads_controlled(
                    &filtered_paths,
                    self.thread_count,
                    &self.control,
                )?;
            } else {
                let all_refs: Vec<&Path> = paths.iter().map(AsRef::as_ref).collect();
                self.control.set_files_discovered(paths.len());
                self.control
                    .set_bytes_total(sum_regular_file_bytes(&all_refs));
                self.control.set_phase(ScanProgressPhase::Hashing);
                self.file_list = self.hasher.hash_files_with_threads_controlled(
                    paths,
                    self.thread_count,
                    &self.control,
                )?;
            }
        } else {
            let mut filtered_paths: Vec<&Path> = Vec::with_capacity(paths.len());
            let mut ignored_count = 0usize;
            let mut hidden_skipped_count = 0usize;

            for path in paths {
                self.control.checkpoint()?;
                let path_ref = path.as_ref();
                if Self::is_excluded_system_path(path_ref) {
                    continue;
                }
                if has_hidden_filter {
                    let is_hidden = match &common_base {
                        Some(base) => self.hidden_filter.is_hidden_under(base, path_ref),
                        None => self.hidden_filter.is_hidden_path(path_ref),
                    };
                    if is_hidden {
                        hidden_skipped_count = hidden_skipped_count.saturating_add(1);
                        continue;
                    }
                }
                if has_ignore_rules {
                    let is_dir = path_ref
                        .symlink_metadata()
                        .is_ok_and(|meta| meta.is_dir());
                    let is_ignored = match &common_base {
                        Some(base) => self.ignore_list.is_ignored_under(base, path_ref, is_dir),
                        None => self.ignore_list.is_ignored(path_ref, is_dir),
                    };
                    if is_ignored {
                        ignored_count = ignored_count.saturating_add(1);
                        continue;
                    }
                }
                filtered_paths.push(path_ref);
            }

            self.control.set_files_discovered(filtered_paths.len());
            self.control
                .set_bytes_total(sum_regular_file_bytes(&filtered_paths));
            self.control.set_phase(ScanProgressPhase::Hashing);
            self.file_list = self.hasher.hash_files_with_threads_controlled(
                &filtered_paths,
                self.thread_count,
                &self.control,
            )?;
            self.ignored_count = ignored_count;
            self.hidden_skipped_count = hidden_skipped_count;
        }

        let (active_time, paused_time) = timer.finish(&self.control);
        self.hash_time = active_time;
        self.paused_time = paused_time;

        Ok(())
    }

    pub fn hash_single_file(
        &mut self,
        path: impl AsRef<Path>,
    ) -> Result<SingleFileHash, BulkHashError> {
        let file_path = path.as_ref();
        let path_display = file_path.to_string_lossy().into_owned();
        self.reset_state(&path_display);
        self.control.reset_progress();
        self.control
            .set_effective_algorithm(self.hasher.get_algorithm());

        if Self::is_excluded_system_path(file_path) {
            return Err(BulkHashError::NotAFile(path_display));
        }

        let (result, paused_time) = self
            .hasher
            .hash_single_file_controlled_with_pause(file_path, &self.control)?;

        self.hash_time = result.get_hash_time();
        self.paused_time = paused_time;
        self.file_list.push(FileInfo::with_metadata(
            result.get_path().to_string(),
            Ok(result.get_hash().to_string()),
            result.get_metadata(),
        ));

        Ok(result)
    }

    fn reset_state(&mut self, start_path: &str) {
        self.file_list.clear();
        self.hasher.reset_counter();
        self.hash_time = Duration::ZERO;
        self.paused_time = Duration::ZERO;
        self.ignored_count = 0;
        self.hidden_skipped_count = 0;
        self.start_path.clear();
        self.start_path.push_str(start_path);
    }

    fn resolve_root_metadata(
        root_path: &Path,
        path_display: &str,
        backup_semantics: bool,
        control: &ScanControl,
    ) -> Result<fs::Metadata, BulkHashError> {
        #[cfg(windows)]
        if backup_semantics {
            use std::os::windows::fs::OpenOptionsExt;

            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            const FILE_SHARE_ALL: u32 = 0x0000_0007;

            control.checkpoint()?;
            let handle = fs::OpenOptions::new()
                .access_mode(0)
                .share_mode(FILE_SHARE_ALL)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(root_path)
                .map_err(|err| {
                    if err.kind() == std::io::ErrorKind::NotFound {
                        BulkHashError::PathNotFound(path_display.to_owned())
                    } else {
                        BulkHashError::from_io(err, path_display.to_owned())
                    }
                })?;
            return handle
                .metadata()
                .map_err(|err| BulkHashError::from_io(err, path_display.to_owned()));
        }

        #[cfg(not(windows))]
        let _ = backup_semantics;

        let exists = root_path
            .try_exists()
            .map_err(|err| BulkHashError::from_io(err, path_display.to_owned()))?;

        if !exists {
            return Err(BulkHashError::PathNotFound(path_display.to_owned()));
        }

        control.checkpoint()?;

        fs::metadata(root_path)
            .map_err(|err| BulkHashError::from_io(err, path_display.to_owned()))
    }

    fn discover_directory_entries(
        &self,
        root_path: &Path,
        path_display: &str,
    ) -> Result<DiscoveredEntries, BulkHashError> {
        #[cfg(windows)]
        if self.backup_semantics {
            let initial_entries = read_dir_windows_backup(root_path, true)
                .map_err(|err| BulkHashError::from_io(err, path_display.to_owned()))?;
            self.control.set_phase(ScanProgressPhase::Discovering);
            return Self::collect_directory_iterative_windows_backup(
                initial_entries,
                root_path,
                &self.control,
                &self.ignore_list,
                self.hidden_filter,
            );
        }

        // Verify the root directory itself is readable so top-level access errors surface directly.
        let initial_entries = fs::read_dir(root_path)
            .map_err(|err| BulkHashError::from_io(err, path_display.to_owned()))?;
        self.control.set_phase(ScanProgressPhase::Discovering);
        Self::collect_directory_iterative(
            initial_entries,
            root_path,
            &self.control,
            &self.ignore_list,
            self.hidden_filter,
        )
    }

    #[cfg(windows)]
    fn collect_directory_iterative_windows_backup(
        initial_entries: Vec<WindowsBackupDirEntry>,
        root_path: &Path,
        control: &ScanControl,
        ignore_list: &IgnoreList,
        hidden_filter: HiddenFileFilter,
    ) -> Result<DiscoveredEntries, BulkHashError> {
        let mut discovered = DiscoveredEntries {
            files: Vec::new(),
            errors: Vec::new(),
            ignored_count: 0,
            hidden_skipped_count: 0,
        };
        let mut dir_stack: Vec<(PathBuf, usize, String, ParentExclusionScope)> = Vec::new();
        let mut rel_stack: Vec<String> = Vec::new();
        let root_scope = ParentExclusionScope::for_root(root_path);

        Self::process_windows_backup_entries(
            initial_entries,
            root_path,
            root_scope,
            &rel_stack,
            &mut dir_stack,
            &mut discovered,
            control,
            ignore_list,
            hidden_filter,
        )?;

        while let Some((current_dir, parent_depth, dir_name, current_scope)) = dir_stack.pop() {
            control.checkpoint()?;

            rel_stack.truncate(parent_depth);
            if !ignore_list.is_empty() {
                rel_stack.push(dir_name);
            }

            match read_dir_windows_backup(&current_dir, false) {
                Ok(entries) => {
                    Self::process_windows_backup_entries(
                        entries,
                        &current_dir,
                        current_scope,
                        &rel_stack,
                        &mut dir_stack,
                        &mut discovered,
                        control,
                        ignore_list,
                        hidden_filter,
                    )?;
                }
                Err(err) => {
                    control.record_file_discovered(0);
                    control.record_file_failed();
                    let dir_str = current_dir.to_string_lossy().into_owned();
                    discovered.errors.push(FileInfo::new(
                        dir_str.clone(),
                        Err(BulkHashError::from_io(err, dir_str)),
                    ));
                }
            }
        }

        Ok(discovered)
    }

    #[cfg(windows)]
    #[allow(clippy::too_many_arguments)]
    fn process_windows_backup_entries(
        entries: Vec<WindowsBackupDirEntry>,
        parent_dir: &Path,
        parent_scope: ParentExclusionScope,
        parent_rel: &[String],
        dir_stack: &mut Vec<(PathBuf, usize, String, ParentExclusionScope)>,
        discovered: &mut DiscoveredEntries,
        control: &ScanControl,
        ignore_list: &IgnoreList,
        hidden_filter: HiddenFileFilter,
    ) -> Result<(), BulkHashError> {
        use crate::core::hash_manager::{
            is_windows_name_surrogate_reparse_tag, is_windows_non_readable_file_reparse_tag,
        };
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        };

        let has_ignore_rules = !ignore_list.is_empty();
        let has_hidden_filter = hidden_filter.is_active();
        let parent_depth = parent_rel.len();

        for entry in entries {
            control.checkpoint()?;

            let is_dir = (entry.attributes & FILE_ATTRIBUTE_DIRECTORY) != 0;
            let is_reparse = (entry.attributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0;

            // Never follow symlinks, directory junctions/mount points, or other name-surrogate
            // reparse points, and skip non-readable special reparse files (e.g. AppExecLink,
            // AF_UNIX sockets, WSL FIFOs/devices) so discovery stays consistent with hashing
            // while still traversing/hashing transparent data reparse points (WOF, Dedup, Cloud).
            if is_reparse {
                let skip_entry = if is_dir {
                    entry.reparse_tag == 0
                        || is_windows_name_surrogate_reparse_tag(entry.reparse_tag)
                } else {
                    is_windows_non_readable_file_reparse_tag(entry.reparse_tag)
                };
                if skip_entry {
                    continue;
                }
            }

            if Self::is_excluded_entry_under(parent_scope, &entry.name) {
                continue;
            }

            if has_hidden_filter && hidden_filter.matches_name(&entry.name) {
                discovered.hidden_skipped_count = discovered.hidden_skipped_count.saturating_add(1);
                continue;
            }

            let name_cow = has_ignore_rules.then(|| entry.name.to_string_lossy());
            if let Some(ref name) = name_cow
                && ignore_list.matches_child(parent_rel, name.as_ref(), is_dir)
            {
                discovered.ignored_count = discovered.ignored_count.saturating_add(1);
                continue;
            }

            if has_hidden_filter && hidden_filter.matches_windows_attributes(entry.attributes) {
                discovered.hidden_skipped_count = discovered.hidden_skipped_count.saturating_add(1);
                continue;
            }

            let entry_path = parent_dir.join(&entry.name);
            if is_dir {
                dir_stack.push((
                    entry_path,
                    if has_ignore_rules { parent_depth } else { 0 },
                    name_cow.map_or_else(String::new, Cow::into_owned),
                    parent_scope.child_scope(&entry.name),
                ));
                continue;
            }

            control.record_file_discovered(entry.size);
            if control.wants_current_file_sample() {
                let display = entry_path.to_string_lossy();
                control.try_set_current_file(display.as_ref());
            }

            discovered.files.push(DiscoveredFile {
                path: entry_path,
                size: entry.size,
                modified: entry.modified,
            });
        }

        Ok(())
    }

    fn collect_directory_iterative(
        initial_entries: fs::ReadDir,
        root_path: &Path,
        control: &ScanControl,
        ignore_list: &IgnoreList,
        hidden_filter: HiddenFileFilter,
    ) -> Result<DiscoveredEntries, BulkHashError> {
        let mut discovered = DiscoveredEntries {
            files: Vec::new(),
            errors: Vec::new(),
            ignored_count: 0,
            hidden_skipped_count: 0,
        };
        // Each stack item stores `(dir_path, parent_depth, segment_name, exclusion_scope)`,
        // maintaining a single reusable `rel_stack` buffer instead of cloning ancestor `Vec<String>`s.
        let mut dir_stack: Vec<(PathBuf, usize, String, ParentExclusionScope)> = Vec::new();
        let mut rel_stack: Vec<String> = Vec::new();
        let root_scope = ParentExclusionScope::for_root(root_path);
        Self::process_read_dir(
            initial_entries,
            root_path,
            root_scope,
            &rel_stack,
            &mut dir_stack,
            &mut discovered,
            control,
            ignore_list,
            hidden_filter,
        )?;

        while let Some((current_dir, parent_depth, dir_name, current_scope)) = dir_stack.pop() {
            control.checkpoint()?;

            rel_stack.truncate(parent_depth);
            if !ignore_list.is_empty() {
                rel_stack.push(dir_name);
            }

            match fs::read_dir(&current_dir) {
                Ok(entries) => {
                    Self::process_read_dir(
                        entries,
                        &current_dir,
                        current_scope,
                        &rel_stack,
                        &mut dir_stack,
                        &mut discovered,
                        control,
                        ignore_list,
                        hidden_filter,
                    )?;
                }
                Err(err) => {
                    control.record_file_discovered(0);
                    control.record_file_failed();
                    let dir_str = current_dir.to_string_lossy().into_owned();
                    discovered.errors.push(FileInfo::new(
                        dir_str.clone(),
                        Err(BulkHashError::from_io(err, dir_str)),
                    ));
                }
            }
        }

        Ok(discovered)
    }

    #[allow(clippy::too_many_arguments)]
    fn process_read_dir(
        entries: fs::ReadDir,
        parent_dir: &Path,
        parent_scope: ParentExclusionScope,
        parent_rel: &[String],
        dir_stack: &mut Vec<(PathBuf, usize, String, ParentExclusionScope)>,
        discovered: &mut DiscoveredEntries,
        control: &ScanControl,
        ignore_list: &IgnoreList,
        hidden_filter: HiddenFileFilter,
    ) -> Result<(), BulkHashError> {
        let has_ignore_rules = !ignore_list.is_empty();
        let has_hidden_filter = hidden_filter.is_active();
        let parent_depth = parent_rel.len();

        for entry_result in entries {
            control.checkpoint()?;

            let entry = match entry_result {
                Ok(entry) => entry,
                Err(err) => {
                    control.record_file_discovered(0);
                    control.record_file_failed();
                    let parent_str = parent_dir.to_string_lossy().into_owned();
                    discovered.errors.push(FileInfo::new(
                        parent_str.clone(),
                        Err(BulkHashError::from_io(err, parent_str)),
                    ));
                    continue;
                }
            };

            let file_type = match entry.file_type() {
                Ok(ft) => ft,
                Err(err) => {
                    control.record_file_discovered(0);
                    control.record_file_failed();
                    let entry_str = entry.path().to_string_lossy().into_owned();
                    discovered.errors.push(FileInfo::new(
                        entry_str.clone(),
                        Err(BulkHashError::from_io(err, entry_str)),
                    ));
                    continue;
                }
            };

            if file_type.is_symlink() {
                continue;
            }

            let is_dir = file_type.is_dir();
            let is_file = file_type.is_file();
            if !is_dir && !is_file {
                continue;
            }

            // Fast name-based filtering BEFORE allocating `entry.path()` (`PathBuf`) or `stat`ing
            let os_name = entry.file_name();
            if Self::is_excluded_entry_under(parent_scope, &os_name) {
                continue;
            }

            if has_hidden_filter && hidden_filter.matches_name(&os_name) {
                discovered.hidden_skipped_count = discovered.hidden_skipped_count.saturating_add(1);
                continue;
            }

            // Run in-memory `ignore_list` matching BEFORE calling OS `entry.metadata()` (Windows/macOS)
            // so ignored entries never incur unnecessary `stat()` syscalls.
            let name_cow = has_ignore_rules.then(|| os_name.to_string_lossy());
            if let Some(ref name) = name_cow
                && ignore_list.matches_child(parent_rel, name.as_ref(), is_dir)
            {
                discovered.ignored_count = discovered.ignored_count.saturating_add(1);
                continue;
            }

            let cached_metadata = if has_hidden_filter && hidden_filter.needs_os_metadata() {
                match Self::filter_hidden_dir_entry_meta(&entry, hidden_filter, discovered, control)
                {
                    HiddenCheckOutcome::Keep(meta) => meta,
                    HiddenCheckOutcome::Skip => continue,
                }
            } else {
                None
            };

            if is_dir {
                let dir_path = entry.path();
                #[cfg(target_os = "linux")]
                if Self::is_excluded_linux_pseudo_fs(&dir_path) {
                    continue;
                }
                dir_stack.push((
                    dir_path,
                    if has_ignore_rules { parent_depth } else { 0 },
                    name_cow.map_or_else(String::new, Cow::into_owned),
                    parent_scope.child_scope(&os_name),
                ));
                continue;
            }

            let entry_path = entry.path();
            let metadata = if let Some(meta) = cached_metadata {
                meta
            } else {
                match entry.metadata() {
                    Ok(meta) => meta,
                    Err(err) => {
                        control.record_file_discovered(0);
                        control.record_file_failed();
                        let entry_str = entry_path.to_string_lossy().into_owned();
                        discovered.errors.push(FileInfo::new(
                            entry_str.clone(),
                            Err(BulkHashError::from_io(err, entry_str)),
                        ));
                        continue;
                    }
                }
            };

            if metadata.is_symlink() || !metadata.is_file() {
                continue;
            }

            let size = metadata.len();
            control.record_file_discovered(size);
            if control.wants_current_file_sample() {
                let display = entry_path.to_string_lossy();
                control.try_set_current_file(display.as_ref());
            }

            discovered.files.push(DiscoveredFile {
                path: entry_path,
                size,
                modified: metadata.modified().ok(),
            });
        }

        Ok(())
    }

    fn filter_hidden_dir_entry_meta(
        entry: &fs::DirEntry,
        hidden_filter: HiddenFileFilter,
        discovered: &mut DiscoveredEntries,
        control: &ScanControl,
    ) -> HiddenCheckOutcome {
        let meta = match entry.metadata() {
            Ok(meta) => meta,
            Err(err) => {
                control.record_file_discovered(0);
                control.record_file_failed();
                let entry_str = entry.path().to_string_lossy().into_owned();
                discovered.errors.push(FileInfo::new(
                    entry_str.clone(),
                    Err(BulkHashError::from_io(err, entry_str)),
                ));
                return HiddenCheckOutcome::Skip;
            }
        };

        if meta.is_symlink() {
            return HiddenCheckOutcome::Skip;
        }

        if hidden_filter.matches_metadata(&meta) {
            discovered.hidden_skipped_count = discovered.hidden_skipped_count.saturating_add(1);
            return HiddenCheckOutcome::Skip;
        }

        HiddenCheckOutcome::Keep(Some(meta))
    }

    fn common_ancestor_dir<P: AsRef<Path>>(paths: &[P]) -> Option<PathBuf> {
        let first = paths.first()?.as_ref();
        if !first.is_absolute() {
            return None;
        }
        let mut prefix = first.parent()?.to_path_buf();
        for item in &paths[1..] {
            let candidate = item.as_ref();
            if !candidate.is_absolute() {
                return None;
            }
            while !candidate.starts_with(&prefix) {
                if !prefix.pop() {
                    return None;
                }
            }
        }
        (!prefix.as_os_str().is_empty()).then_some(prefix)
    }

    fn normalize_lexical(path: &Path) -> PathBuf {
        let mut normalized = PathBuf::new();
        for comp in path.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => {
                    if !matches!(
                        normalized.components().next_back(),
                        Some(Component::RootDir | Component::Prefix(_)) | None
                    ) {
                        normalized.pop();
                    }
                }
                other => normalized.push(other.as_os_str()),
            }
        }
        normalized
    }

    fn is_excluded_entry_under(parent_scope: ParentExclusionScope, child_name: &OsStr) -> bool {
        #[cfg(target_os = "linux")]
        match parent_scope {
            ParentExclusionScope::LinuxRoot => {
                let bytes = child_name.as_encoded_bytes();
                return matches!(bytes, b"proc" | b"sys" | b"dev");
            }
            ParentExclusionScope::LinuxRun => {
                let bytes = child_name.as_encoded_bytes();
                // Allow removable media (`/run/media`), `/run/mnt`, and XDG portals/GVFS (`/run/user`)
                return !matches!(bytes, b"media" | b"mnt" | b"user");
            }
            ParentExclusionScope::None => {}
        }

        #[cfg(not(target_os = "linux"))]
        let _ = parent_scope;

        if cfg!(target_os = "windows")
            && let Some(name) = child_name.to_str()
            && crate::core::hidden_filter::is_windows_excluded_system_file(name)
        {
            return true;
        }

        false
    }

    fn is_excluded_normalized_path(check_path: &Path) -> bool {
        if cfg!(target_os = "linux") {
            if check_path.starts_with("/proc")
                || check_path.starts_with("/sys")
                || check_path.starts_with("/dev")
            {
                return true;
            }
            if check_path.starts_with("/run")
                && !check_path.starts_with("/run/media")
                && !check_path.starts_with("/run/mnt")
                && !check_path.starts_with("/run/user")
            {
                return true;
            }
        }

        if cfg!(target_os = "windows")
            && let Some(name) = check_path.file_name().and_then(|n| n.to_str())
            && crate::core::hidden_filter::is_windows_excluded_system_file(name)
        {
            return true;
        }

        false
    }

    #[cfg(target_os = "linux")]
    fn is_excluded_linux_pseudo_fs(path: &Path) -> bool {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let Ok(c_path) = CString::new(path.as_os_str().as_bytes()) else {
            return false;
        };
        let mut stat = std::mem::MaybeUninit::<libc::statfs>::zeroed();
        // SAFETY: `c_path` is a valid NUL-terminated C string and `stat` is a valid writable
        // `libc::statfs` buffer.
        let rc = unsafe { libc::statfs(c_path.as_ptr(), stat.as_mut_ptr()) };
        if rc != 0 {
            return false;
        }
        // SAFETY: `libc::statfs` succeeded (returned 0) and initialized `stat`.
        let stat = unsafe { stat.assume_init() };
        matches!(stat.f_type, libc::PROC_SUPER_MAGIC | libc::SYSFS_MAGIC)
    }

    fn is_excluded_system_path(path: &Path) -> bool {
        let normalized = if path
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
        {
            Cow::Owned(Self::normalize_lexical(path))
        } else {
            Cow::Borrowed(path)
        };

        if Self::is_excluded_normalized_path(normalized.as_ref()) {
            return true;
        }

        if let Ok(canonical) = fs::canonicalize(path)
            && Self::is_excluded_normalized_path(&canonical)
        {
            return true;
        }

        #[cfg(target_os = "linux")]
        if Self::is_excluded_linux_pseudo_fs(path) {
            return true;
        }

        false
    }

    pub fn get_list(&self) -> &[FileInfo] {
        &self.file_list
    }

    fn compute_file_info(&mut self, path: &Path) -> Result<FileInfo, BulkHashError> {
        self.hasher.hash_file_info_controlled(path, &self.control)
    }

    pub fn get_hash_manager(&self) -> &HashManager {
        &self.hasher
    }

    #[must_use]
    pub const fn get_total_size(&self) -> u64 {
        self.hasher.get_bytes_hashed()
    }

    pub fn get_algorithm(&self) -> HashAlgorithm {
        self.hasher.get_algorithm()
    }

    pub fn set_algorithm(&mut self, algorithm: HashAlgorithm) {
        self.hasher.set_algorithm(algorithm);
    }

    pub fn get_path(&self) -> &str {
        &self.start_path
    }

    pub fn get_hash_time(&self) -> Duration {
        self.hash_time
    }

    pub fn get_paused_time(&self) -> Duration {
        self.paused_time
    }
}

#[cfg(any(windows, test))]
fn windows_filetime_to_system_time(filetime: i64) -> Option<std::time::SystemTime> {
    const WINDOWS_TO_UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;
    const TICKS_PER_SECOND: u64 = 10_000_000;

    let ticks = u64::try_from(filetime).ok()?;
    if ticks == 0 {
        return None;
    }

    if ticks >= WINDOWS_TO_UNIX_EPOCH_TICKS {
        let diff = ticks - WINDOWS_TO_UNIX_EPOCH_TICKS;
        let secs = diff / TICKS_PER_SECOND;
        let nanos = u32::try_from((diff % TICKS_PER_SECOND) * 100).ok()?;
        std::time::UNIX_EPOCH.checked_add(Duration::new(secs, nanos))
    } else {
        let diff = WINDOWS_TO_UNIX_EPOCH_TICKS - ticks;
        let secs = diff / TICKS_PER_SECOND;
        let nanos = u32::try_from((diff % TICKS_PER_SECOND) * 100).ok()?;
        std::time::UNIX_EPOCH.checked_sub(Duration::new(secs, nanos))
    }
}

#[cfg(windows)]
struct WindowsBackupDirEntry {
    name: std::ffi::OsString,
    attributes: u32,
    reparse_tag: u32,
    size: u64,
    modified: Option<std::time::SystemTime>,
}

#[cfg(windows)]
fn read_dir_windows_backup(
    dir_path: &Path,
    is_root: bool,
) -> std::io::Result<Vec<WindowsBackupDirEntry>> {
    use crate::core::hash_manager::{
        is_windows_name_surrogate_reparse_tag, windows_file_identity, windows_handle_attribute_tag,
    };
    use std::ffi::OsString;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_FILES, GetLastError};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, FileFullDirectoryInfo, GetFileInformationByHandleEx,
        SYNCHRONIZE,
    };

    const BUFFER_U64_LEN: usize = 8192; // 64 KiB, guaranteed 8-byte aligned

    let mut flags = FILE_FLAG_BACKUP_SEMANTICS;
    if !is_root {
        flags |= FILE_FLAG_OPEN_REPARSE_POINT;
    }

    let mut dir_file = fs::OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(flags)
        .open(dir_path)?;

    if !is_root {
        let meta = dir_file.metadata()?;
        let attrs = meta.file_attributes();
        if (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0 {
            return Ok(Vec::new());
        }
        if (attrs & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            let tag_info = windows_handle_attribute_tag(&dir_file)?;
            if (tag_info.FileAttributes & FILE_ATTRIBUTE_DIRECTORY) == 0
                || tag_info.ReparseTag == 0
                || is_windows_name_surrogate_reparse_tag(tag_info.ReparseTag)
            {
                return Ok(Vec::new());
            }

            // Non-surrogate reparse directory (e.g. OneDrive / Cloud Filter): keep the initial
            // handle open and verify NTFS file identity after re-opening without
            // `FILE_FLAG_OPEN_REPARSE_POINT` so symlink/junction swap TOCTOU is impossible.
            let Some(initial_id) = windows_file_identity(&dir_file)? else {
                return Ok(Vec::new());
            };
            let resolved_dir = fs::OpenOptions::new()
                .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(dir_path)?;
            let resolved_meta = resolved_dir.metadata()?;
            if (resolved_meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY) == 0
                || windows_file_identity(&resolved_dir)? != Some(initial_id)
            {
                return Ok(Vec::new());
            }
            dir_file = resolved_dir;
        }
    }

    let handle = dir_file.as_raw_handle();
    let mut aligned_buf = vec![0u64; BUFFER_U64_LEN];
    let buf_byte_len = aligned_buf.len() * size_of::<u64>();
    let buf_byte_len_u32 = u32::try_from(buf_byte_len).expect("64 KiB fits in u32");
    let mut entries = Vec::new();

    loop {
        // SAFETY: `handle` is a valid directory handle owned by `dir_file` and `aligned_buf`
        // provides `buf_byte_len_u32` writable bytes aligned to 8 bytes as required by
        // `FILE_FULL_DIR_INFO`.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileFullDirectoryInfo,
                aligned_buf.as_mut_ptr().cast(),
                buf_byte_len_u32,
            )
        };
        if ok == 0 {
            // SAFETY: Calling `GetLastError` immediately after a failed Win32 API call.
            let code = unsafe { GetLastError() };
            if code == ERROR_NO_MORE_FILES {
                break;
            }
            return Err(std::io::Error::from_raw_os_error(code.cast_signed()));
        }

        // SAFETY: `aligned_buf` is initialized and valid for `buf_byte_len` readable bytes.
        let raw_bytes =
            unsafe { std::slice::from_raw_parts(aligned_buf.as_ptr().cast::<u8>(), buf_byte_len) };

        parse_windows_full_dir_info_buffer(
            raw_bytes,
            |wide, attributes, reparse_tag, size, modified| {
                entries.push(WindowsBackupDirEntry {
                    name: OsString::from_wide(&wide),
                    attributes,
                    reparse_tag,
                    size,
                    modified,
                });
            },
        );
    }

    Ok(entries)
}

/// Exact byte length of the fixed header in `FILE_FULL_DIR_INFO` prior to the variable-length
/// `FileName` UTF-16 array (68 bytes, vs. `size_of::<FILE_FULL_DIR_INFO>() == 72` due to
/// `FileName: [u16; 1]` and 8-byte struct tail padding).
#[cfg(any(windows, test))]
const FILE_FULL_DIR_INFO_HEADER_BYTES: usize = 68;

#[cfg(windows)]
const _: () = {
    use std::mem::offset_of;
    use windows_sys::Win32::Storage::FileSystem::FILE_FULL_DIR_INFO;

    assert!(offset_of!(FILE_FULL_DIR_INFO, NextEntryOffset) == 0);
    assert!(offset_of!(FILE_FULL_DIR_INFO, LastWriteTime) == 24);
    assert!(offset_of!(FILE_FULL_DIR_INFO, EndOfFile) == 40);
    assert!(offset_of!(FILE_FULL_DIR_INFO, FileAttributes) == 56);
    assert!(offset_of!(FILE_FULL_DIR_INFO, FileNameLength) == 60);
    assert!(offset_of!(FILE_FULL_DIR_INFO, EaSize) == 64);
    assert!(offset_of!(FILE_FULL_DIR_INFO, FileName) == FILE_FULL_DIR_INFO_HEADER_BYTES);
};

#[cfg(any(windows, test))]
fn parse_windows_full_dir_info_buffer(
    raw_bytes: &[u8],
    mut on_entry: impl FnMut(Vec<u16>, u32, u32, u64, Option<std::time::SystemTime>),
) {
    let mut offset = 0usize;
    while let Some(name_start) = offset.checked_add(FILE_FULL_DIR_INFO_HEADER_BYTES) {
        let Some(header) = raw_bytes.get(offset..name_start) else {
            break;
        };

        let next_entry_offset = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let last_write_time = i64::from_le_bytes([
            header[24], header[25], header[26], header[27], header[28], header[29], header[30],
            header[31],
        ]);
        let end_of_file = i64::from_le_bytes([
            header[40], header[41], header[42], header[43], header[44], header[45], header[46],
            header[47],
        ]);
        let file_attributes = u32::from_le_bytes([header[56], header[57], header[58], header[59]]);
        let file_name_length = u32::from_le_bytes([header[60], header[61], header[62], header[63]]);
        let ea_size = u32::from_le_bytes([header[64], header[65], header[66], header[67]]);

        let name_bytes_len = usize::try_from(file_name_length).unwrap_or(0);
        if name_bytes_len > 0
            && name_bytes_len.is_multiple_of(2)
            && let Some(name_end) = name_start.checked_add(name_bytes_len)
            && let Some(name_bytes) = raw_bytes.get(name_start..name_end)
        {
            let wide: Vec<u16> = name_bytes
                .chunks_exact(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();

            let is_dot = wide.as_slice() == [u16::from(b'.')]
                || wide.as_slice() == [u16::from(b'.'), u16::from(b'.')];
            if !is_dot {
                on_entry(
                    wide,
                    file_attributes,
                    ea_size,
                    u64::try_from(end_of_file).unwrap_or(0),
                    windows_filetime_to_system_time(last_write_time),
                );
            }
        }

        if next_entry_offset == 0 {
            break;
        }
        let next_delta = usize::try_from(next_entry_offset).unwrap_or(0);
        if next_delta == 0 {
            break;
        }
        let Some(next_offset) = offset.checked_add(next_delta) else {
            break;
        };
        offset = next_offset;
    }
}

#[cfg(test)]
mod windows_filetime_tests {
    use super::{
        FILE_FULL_DIR_INFO_HEADER_BYTES, parse_windows_full_dir_info_buffer,
        windows_filetime_to_system_time,
    };
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn converts_windows_filetime_to_system_time() {
        assert_eq!(windows_filetime_to_system_time(0), None);
        assert_eq!(windows_filetime_to_system_time(-1), None);
        // 1970-01-01T00:00:00Z
        assert_eq!(
            windows_filetime_to_system_time(116_444_736_000_000_000),
            Some(UNIX_EPOCH)
        );
        // 1970-01-01T00:00:01.25Z
        assert_eq!(
            windows_filetime_to_system_time(116_444_736_012_500_000),
            Some(UNIX_EPOCH + Duration::new(1, 250_000_000))
        );
    }

    #[test]
    fn parses_tight_70_byte_full_dir_info_entry_without_tail_padding() {
        // 68-byte header + 2-byte UTF-16 name ("a") = 70 bytes (< 72-byte `size_of::<FILE_FULL_DIR_INFO>()`).
        let mut buf = vec![0u8; FILE_FULL_DIR_INFO_HEADER_BYTES + 2];
        // NextEntryOffset = 0
        buf[24..32].copy_from_slice(&116_444_736_000_000_000_i64.to_le_bytes());
        buf[40..48].copy_from_slice(&42_i64.to_le_bytes());
        buf[56..60].copy_from_slice(&0x20_u32.to_le_bytes()); // FILE_ATTRIBUTE_ARCHIVE
        buf[60..64].copy_from_slice(&2_u32.to_le_bytes()); // FileNameLength = 2 bytes
        buf[64..68].copy_from_slice(&0x8000_0017_u32.to_le_bytes()); // EaSize / ReparseTag
        buf[68..70].copy_from_slice(&u16::from(b'a').to_le_bytes());

        let mut parsed = Vec::new();
        parse_windows_full_dir_info_buffer(&buf, |wide, attrs, tag, size, modified| {
            parsed.push((wide, attrs, tag, size, modified));
        });

        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].0, vec![u16::from(b'a')]);
        assert_eq!(parsed[0].1, 0x20);
        assert_eq!(parsed[0].2, 0x8000_0017);
        assert_eq!(parsed[0].3, 42);
        assert_eq!(parsed[0].4, Some(UNIX_EPOCH));
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_exclusion_tests {
    use super::{ParentExclusionScope, ScanManager};
    use std::ffi::OsStr;
    use std::os::unix::fs::symlink;
    use std::path::Path;

    #[test]
    fn unnormalized_root_path_still_excludes_pseudo_fs_entries() {
        let scope = ParentExclusionScope::for_root(Path::new("/tmp/.."));
        assert_eq!(scope, ParentExclusionScope::LinuxRoot);
        assert!(ScanManager::is_excluded_entry_under(scope, OsStr::new("proc")));
        assert!(ScanManager::is_excluded_entry_under(scope, OsStr::new("sys")));
        assert!(ScanManager::is_excluded_entry_under(scope, OsStr::new("dev")));
        assert!(!ScanManager::is_excluded_entry_under(scope, OsStr::new("etc")));

        let run_scope = scope.child_scope(OsStr::new("run"));
        assert_eq!(run_scope, ParentExclusionScope::LinuxRun);
        assert!(ScanManager::is_excluded_entry_under(run_scope, OsStr::new("dbus")));
        assert!(!ScanManager::is_excluded_entry_under(run_scope, OsStr::new("media")));
    }

    #[test]
    fn symlink_to_proc_is_excluded() {
        let unique = format!(
            "bulkhash-proc-link-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let link_path = std::env::temp_dir().join(unique);
        symlink(Path::new("/proc/self/status"), &link_path).expect("create symlink to /proc");

        let excluded = ScanManager::is_excluded_system_path(&link_path);
        let _ = std::fs::remove_file(&link_path);

        assert!(excluded, "symlink pointing into /proc must be excluded");
    }
}
