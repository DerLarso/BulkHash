use crate::core::diff::DiffFileEntry;
use crate::core::io::bulk_hash_error::BulkHashError;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_UNIQUE_TEMP_ATTEMPTS: usize = 64;

static EXPORT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

#[allow(clippy::trivially_copy_pass_by_ref)]
pub(crate) const fn default_true() -> bool {
    true
}

pub(crate) fn io_err(source: io::Error) -> BulkHashError {
    BulkHashError::Io { path: None, source }
}

pub(crate) struct StatusBucket<'a> {
    pub(crate) entries: Vec<&'a DiffFileEntry>,
    pub(crate) total_matching: usize,
}

impl<'a> StatusBucket<'a> {
    pub(crate) const fn new() -> Self {
        Self {
            entries: Vec::new(),
            total_matching: 0,
        }
    }

    pub(crate) fn push(&mut self, entry: &'a DiffFileEntry, cap: Option<usize>) {
        self.total_matching = self.total_matching.saturating_add(1);
        if cap.is_none_or(|limit| self.entries.len() < limit) {
            self.entries.push(entry);
        }
    }
}

pub(crate) struct CountingWriter<W> {
    inner: W,
    pub(crate) bytes_written: u64,
}

impl<W> CountingWriter<W> {
    pub(crate) const fn new(inner: W) -> Self {
        Self {
            inner,
            bytes_written: 0,
        }
    }
}

impl<W: Write> Write for CountingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.bytes_written = self.bytes_written.saturating_add(written as u64);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Validates a destination path for an export file with the given lowercase extension.
pub(crate) fn validate_destination_path(
    raw: &str,
    expected_ext: &str,
) -> Result<PathBuf, BulkHashError> {
    if raw.trim().is_empty() {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'destination_path' must not be empty",
        )));
    }
    if raw.contains('\0') {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'destination_path' must not contain NUL bytes",
        )));
    }
    let has_traversal = Path::new(raw)
        .components()
        .any(|component| matches!(component, Component::ParentDir))
        || raw.split(['/', '\\']).any(|segment| segment == "..");
    if has_traversal {
        return Err(BulkHashError::InvalidArgument(String::from(
            "'destination_path' must not contain '..' path traversal segments",
        )));
    }

    let path = PathBuf::from(raw);
    let has_expected_ext = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case(expected_ext));
    if !has_expected_ext {
        return Err(BulkHashError::InvalidFileExtension {
            path: raw.to_owned(),
            expected: vec![expected_ext.to_owned()],
        });
    }

    Ok(path)
}

pub(crate) fn normalize_query(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

pub(crate) fn normalize_extension(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim().trim_start_matches('.');
    (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
}

pub(crate) fn entry_matches_filters(
    entry: &DiffFileEntry,
    query_lower: Option<&str>,
    ext_lower: Option<&str>,
) -> bool {
    if let Some(ext) = ext_lower {
        let matches_ext = matches_extension(entry.name(), ext)
            || entry
                .left_name()
                .is_some_and(|left_name| matches_extension(left_name, ext));
        if !matches_ext {
            return false;
        }
    }
    if let Some(q) = query_lower {
        let matches_q = contains_ignore_case(entry.relative_path(), q)
            || entry
                .left_name()
                .is_some_and(|left_name| contains_ignore_case(left_name, q));
        if !matches_q {
            return false;
        }
    }
    true
}

fn matches_extension(name: &str, ext_lower: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            if ext.is_ascii() && ext_lower.is_ascii() {
                ext.eq_ignore_ascii_case(ext_lower)
            } else {
                ext.chars()
                    .flat_map(char::to_lowercase)
                    .eq(ext_lower.chars())
            }
        })
}

fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let h = haystack.as_bytes();
        let n = needle_lower.as_bytes();
        let Some((&first, rest)) = n.split_first() else {
            return true;
        };
        return h.windows(n.len()).any(|window| {
            window[0].to_ascii_lowercase() == first && window[1..].eq_ignore_ascii_case(rest)
        });
    }
    haystack.to_lowercase().contains(needle_lower)
}

fn create_unique_export_temp_file(parent_dir: &Path) -> Result<(PathBuf, File), BulkHashError> {
    let pid = std::process::id();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();

    for _ in 0..MAX_UNIQUE_TEMP_ATTEMPTS {
        let seq = EXPORT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        // Short, fixed-prefix temporary filename avoids `ENAMETOOLONG` even when the destination
        // filename is close to the OS filename length limit (255 bytes).
        let candidate = parent_dir.join(format!(".bulkhash-export-{pid}-{nanos}-{seq}.tmp"));
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }

        match options.open(&candidate) {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => {
                return Err(BulkHashError::from_io(
                    err,
                    candidate.to_string_lossy().into_owned(),
                ));
            }
        }
    }

    Err(BulkHashError::Io {
        path: Some(parent_dir.to_string_lossy().into_owned()),
        source: io::Error::new(
            io::ErrorKind::AlreadyExists,
            "could not allocate a unique temporary file for export",
        ),
    })
}

/// Atomically writes an export artifact to `dest` via a freshly created (`O_CREAT | O_EXCL`)
/// staging file in the destination's parent directory, followed by `flush()`, `sync_all()`, and
/// atomic `fs::rename`.
pub(crate) fn write_export_file_atomically<T, F>(
    dest: &Path,
    write_fn: F,
) -> Result<T, BulkHashError>
where
    F: FnOnce(&mut BufWriter<File>) -> Result<T, BulkHashError>,
{
    let dest_display = dest.to_string_lossy().into_owned();
    let parent_dir = match dest.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let parent_display = parent_dir.to_string_lossy().into_owned();
    let parent_exists = parent_dir
        .try_exists()
        .map_err(|err| BulkHashError::from_io(err, parent_display.clone()))?;
    if !parent_exists {
        return Err(BulkHashError::PathNotFound(parent_display));
    }
    if !parent_dir.is_dir() {
        return Err(BulkHashError::NotADirectory(parent_display));
    }

    let dest_exists = dest
        .try_exists()
        .map_err(|err| BulkHashError::from_io(err, dest_display.clone()))?;
    if dest_exists && dest.is_dir() {
        return Err(BulkHashError::NotAFile(dest_display));
    }

    let (temp_path, file) = create_unique_export_temp_file(parent_dir)?;
    let temp_display = temp_path.to_string_lossy().into_owned();

    let write_result = (|| -> Result<T, BulkHashError> {
        let mut buffered = BufWriter::with_capacity(64 * 1024, file);
        let stats = write_fn(&mut buffered).map_err(|err| match err {
            BulkHashError::Io { path: None, source } => BulkHashError::Io {
                path: Some(temp_display.clone()),
                source,
            },
            other => other,
        })?;
        buffered
            .flush()
            .map_err(|err| BulkHashError::from_io(err, temp_display.clone()))?;
        let inner_file = buffered
            .into_inner()
            .map_err(|err| BulkHashError::from_io(err.into_error(), temp_display.clone()))?;
        inner_file
            .sync_all()
            .map_err(|err| BulkHashError::from_io(err, temp_display.clone()))?;
        Ok(stats)
    })();

    let stats = match write_result {
        Ok(stats) => stats,
        Err(err) => {
            let _ = fs::remove_file(&temp_path);
            return Err(err);
        }
    };

    #[cfg(unix)]
    if let Ok(existing_meta) = fs::symlink_metadata(dest)
        && !existing_meta.file_type().is_symlink()
    {
        let _ = fs::set_permissions(&temp_path, existing_meta.permissions());
    }

    // `std::fs::rename` uses atomic `rename(2)` on Unix and `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING)`
    // on Windows without deleting `dest` first.
    if let Err(err) = fs::rename(&temp_path, dest) {
        let _ = fs::remove_file(&temp_path);
        return Err(BulkHashError::from_io(err, dest_display));
    }

    Ok(stats)
}
