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
        }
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

        let exists = root_path
            .try_exists()
            .map_err(|err| BulkHashError::from_io(err, path_display.clone()))?;

        if !exists {
            return Err(BulkHashError::PathNotFound(path_display));
        }

        self.control.checkpoint()?;

        if Self::is_excluded_system_path(root_path) {
            let (active_time, paused_time) = timer.finish(&self.control);
            self.hash_time = active_time;
            self.paused_time = paused_time;
            return Ok(());
        }

        let root_metadata = fs::metadata(root_path)
            .map_err(|err| BulkHashError::from_io(err, path_display.clone()))?;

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
            // Verify the root directory itself is readable so top-level access errors surface directly.
            let initial_entries = fs::read_dir(root_path)
                .map_err(|err| BulkHashError::from_io(err, path_display.clone()))?;
            self.control.set_phase(ScanProgressPhase::Discovering);
            let mut discovered = Self::collect_directory_iterative(
                initial_entries,
                root_path,
                &self.control,
                &self.ignore_list,
                self.hidden_filter,
            )?;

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
