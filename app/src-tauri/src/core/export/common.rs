use crate::core::io::bulk_hash_error::BulkHashError;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_UNIQUE_TEMP_ATTEMPTS: usize = 64;

static EXPORT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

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
