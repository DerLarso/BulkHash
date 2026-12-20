use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        LazyLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use chrono::{DateTime, Local, SecondsFormat, Utc};
use serde_json::Value;
use sha2::{Digest, Sha256};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::core::{
    hash_manager::HashAlgorithm,
    io::{
        bulk_hash_error::BulkHashError,
        compression::{
            ArchiveCompressionMethod, ArchiveCompressionStats, CompressionLevel,
            CompressionMetadata, parse_compression_metadata,
        },
        directory_node::DirectoryNode,
        encryption::{
            ENCRYPTED_TREE_ENTRY, EncryptionOptions, PayloadCompression, build_tree_aad,
            decrypt_owned_tree_ciphertext_in_place, decrypt_owned_tree_payload,
            encrypt_directory_tree_with_compression, parse_encryption_metadata,
            prepare_encryption_metadata_with_compression,
        },
        meta_data::MetaData,
        migration::{
            ArchiveVersionInfo, CURRENT_FORMAT_VERSION, FORMAT_VERSION_V2, FORMAT_VERSION_V3,
            MigrationRegistry, MigrationReport, SnapshotPayload, extract_format_version,
            required_entries_for_archive,
        },
    },
    structs::bulk_hash_file_struct::BulkHashFileStruct,
};

const MAX_META_BYTES: u64 = 1024 * 1024; // 1 MiB
const MAX_HASH_BYTES: u64 = 1024; // 1 KiB
const MAX_TREE_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB
/// Accommodates worst-case Deflate expansion (~0.03%) plus the 16-byte AES-GCM authentication tag.
const MAX_ENCRYPTED_TREE_BYTES: u64 = MAX_TREE_BYTES + (1024 * 1024); // 513 MiB
/// Upper bound on pre-allocation derived from untrusted ZIP central directory entry sizes.
const MAX_ENTRY_PREALLOC_BYTES: u64 = 8 * 1024 * 1024; // 8 MiB
const MAX_ARCHIVE_ENTRIES: usize = 64;
const MAX_UNIQUE_PATH_ATTEMPTS: usize = 10_000;
const STREAM_WRITE_BUFFER_BYTES: usize = 64 * 1024;

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);
static BUILTIN_MIGRATION_REGISTRY: LazyLock<MigrationRegistry> =
    LazyLock::new(MigrationRegistry::with_builtin_migrations);

/// Streaming `Write` adapter that feeds every written byte into a `Sha256` digest while
/// forwarding to the underlying writer (e.g., `ZipWriter`), avoiding buffering the full
/// `tree.json` payload in memory when saving snapshots.
struct Sha256HashingWriter<W> {
    inner: W,
    hasher: Sha256,
}

impl<W> Sha256HashingWriter<W> {
    fn new(inner: W) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
        }
    }

    fn finalize_hex(self) -> String {
        hex::encode(self.hasher.finalize())
    }
}

impl<W: Write> Write for Sha256HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        if let Some(chunk) = buf.get(..written) {
            self.hasher.update(chunk);
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

struct ProbedArchive {
    archive: ZipArchive<BufReader<File>>,
    archive_file_size: u64,
    entries: Vec<String>,
    meta_bytes: Vec<u8>,
    meta_value: Value,
    version: usize,
    encrypted: bool,
    path_display: String,
}

/// Lightweight metadata probe returned by [`FileManager::inspect_metadata`] without reading,
/// decompressing, or decrypting `tree.json` / `tree.enc`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ArchiveMetadataInfo {
    /// Parsed snapshot metadata from `meta.json`.
    pub meta: MetaData,
    /// Hex SHA-256 digest stored in `hash.sha256` (hashes `tree.json` or `tree.enc`).
    pub archive_hash: String,
    /// On-disk `.hashed` format version recorded in `meta.json`.
    pub version: usize,
    /// Whether the archive uses password encryption (`tree.enc`).
    pub encrypted: bool,
    /// Whether opening this archive will migrate it to [`CURRENT_FORMAT_VERSION`].
    pub needs_migration: bool,
}

/// Complete output metadata returned when saving a `.hashed` archive to disk, including the
/// effective [`MetaData`] written into `meta.json` (with populated encryption and compression
/// headers) and the hex SHA-256 digest of the plaintext `tree.json` payload.
#[derive(Debug, Clone)]
pub struct SavedSnapshotArchive {
    pub path: PathBuf,
    pub meta: MetaData,
    pub tree_hash: String,
}

/// Combined single-open inspection report returned by [`FileManager::inspect_archive`].
#[derive(Debug, Clone)]
pub struct InspectedArchive {
    pub version_info: ArchiveVersionInfo,
    pub compression_stats: ArchiveCompressionStats,
    pub metadata: Option<ArchiveMetadataInfo>,
}

/// Builder-style configuration for saving `.hashed` snapshot archives.
///
/// Combines configurable ZIP/payload compression strength ([`CompressionLevel`]) with optional
/// AES-256-GCM + Argon2id snapshot encryption ([`EncryptionOptions`]).
#[derive(Debug, Clone, Default)]
pub struct SaveOptions {
    compression: CompressionLevel,
    encryption: Option<EncryptionOptions>,
}

impl SaveOptions {
    /// Creates default save options ([`CompressionLevel::BALANCED`], unencrypted).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            compression: CompressionLevel::BALANCED,
            encryption: None,
        }
    }

    /// Configures the `.hashed` ZIP / payload compression level (`0` = Stored, `1..=9` = DEFLATE).
    #[must_use]
    pub const fn with_compression(mut self, compression: CompressionLevel) -> Self {
        self.compression = compression;
        self
    }

    /// Enables AES-256-GCM + Argon2id snapshot encryption with `encryption`.
    #[must_use]
    pub fn with_encryption(mut self, encryption: EncryptionOptions) -> Self {
        self.encryption = Some(encryption);
        self
    }

    /// Sets optional snapshot encryption (`Some` to encrypt, `None` for plaintext).
    #[must_use]
    pub fn with_optional_encryption(mut self, encryption: Option<EncryptionOptions>) -> Self {
        self.encryption = encryption;
        self
    }

    #[must_use]
    pub const fn compression(&self) -> CompressionLevel {
        self.compression
    }

    #[must_use]
    pub const fn encryption(&self) -> Option<&EncryptionOptions> {
        self.encryption.as_ref()
    }

    /// Validates configured save options (e.g., encryption password and KDF safety bounds).
    ///
    /// # Errors
    ///
    /// Propagates [`EncryptionOptions::validate`] errors when encryption is enabled.
    pub fn validate(&self) -> Result<(), BulkHashError> {
        if let Some(enc) = &self.encryption {
            enc.validate()?;
        }
        Ok(())
    }
}

pub struct FileManager {}

impl FileManager {
    /// Saves an unencrypted snapshot into `folder` using the current `.hashed` format version
    /// and default balanced ZIP compression ([`CompressionLevel::BALANCED`]).
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::PathNotFound`], [`BulkHashError::NotADirectory`],
    /// [`BulkHashError::UnsupportedVersion`], or I/O / serialization errors.
    pub fn save_file(
        folder: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
    ) -> Result<PathBuf, BulkHashError> {
        Self::save_file_internal(
            folder.as_ref(),
            json,
            meta,
            CompressionLevel::default(),
            None,
        )
    }

    /// Saves an unencrypted snapshot into `folder` using the specified [`CompressionLevel`]
    /// (`0` = uncompressed `Stored` for maximum speed, `1..=9` = ZIP DEFLATE from fast to smallest).
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::PathNotFound`], [`BulkHashError::NotADirectory`],
    /// [`BulkHashError::UnsupportedVersion`], or I/O / serialization errors.
    pub fn save_file_with_compression(
        folder: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
        compression: CompressionLevel,
    ) -> Result<PathBuf, BulkHashError> {
        Self::save_file_internal(folder.as_ref(), json, meta, compression, None)
    }

    /// Saves a password-protected (AES-256-GCM + Argon2id) snapshot into `folder` using the
    /// current `.hashed` format version and default balanced compression.
    ///
    /// A fresh cryptographically random 128-bit salt and 96-bit nonce are generated on every call,
    /// and the serialized `meta.json` bytes are cryptographically bound as AES-GCM AAD.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::PathNotFound`], [`BulkHashError::NotADirectory`],
    /// [`BulkHashError::UnsupportedVersion`], [`BulkHashError::EmptyPassword`],
    /// [`BulkHashError::InvalidEncryptionParameters`], [`BulkHashError::EncryptionFailed`], or
    /// I/O / serialization errors.
    pub fn save_file_encrypted(
        folder: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
        options: &EncryptionOptions,
    ) -> Result<PathBuf, BulkHashError> {
        Self::save_file_internal(
            folder.as_ref(),
            json,
            meta,
            CompressionLevel::default(),
            Some(options),
        )
    }

    /// Saves a snapshot into `folder`, optionally encrypting the file tree when `encryption` is
    /// `Some`, using default balanced compression.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::PathNotFound`], [`BulkHashError::NotADirectory`],
    /// [`BulkHashError::UnsupportedVersion`], encryption errors, or I/O / serialization errors.
    pub fn save_file_with_encryption(
        folder: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
        encryption: Option<&EncryptionOptions>,
    ) -> Result<PathBuf, BulkHashError> {
        Self::save_file_internal(
            folder.as_ref(),
            json,
            meta,
            CompressionLevel::default(),
            encryption,
        )
    }

    /// Saves a snapshot into `folder` using unified [`SaveOptions`] (combining ZIP/payload
    /// compression level and optional AES-256-GCM encryption).
    ///
    /// For encrypted snapshots:
    /// - `meta.json` and `hash.sha256` use `options.compression()` in the ZIP container.
    /// - `tree.enc` is always stored uncompressed (`Stored`) in the ZIP container because
    ///   ciphertext is incompressible; instead, `options.compression()` controls the inner
    ///   pre-encryption DEFLATE level (unless `PayloadCompression::None` was explicitly selected
    ///   on [`EncryptionOptions`], which is always respected).
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::PathNotFound`], [`BulkHashError::NotADirectory`],
    /// [`BulkHashError::UnsupportedVersion`], encryption errors, or I/O / serialization errors.
    pub fn save_file_with_options(
        folder: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
        options: &SaveOptions,
    ) -> Result<PathBuf, BulkHashError> {
        Ok(Self::save_snapshot_with_options(folder, json, meta, options)?.path)
    }

    /// Saves a snapshot into `folder` using [`SaveOptions`] and returns the written path, the
    /// effective [`MetaData`] persisted in `meta.json`, and the plaintext `tree.json` SHA-256
    /// digest without re-serializing the tree.
    pub fn save_snapshot_with_options(
        folder: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
        options: &SaveOptions,
    ) -> Result<SavedSnapshotArchive, BulkHashError> {
        options.validate()?;
        Self::save_snapshot_internal(
            folder.as_ref(),
            json,
            meta,
            options.compression(),
            options.encryption(),
        )
    }

    /// Saves an unencrypted snapshot atomically to the exact `.hashed` file path `destination`
    /// using default balanced ZIP compression ([`CompressionLevel::BALANCED`]).
    ///
    /// Designed for explicit "Save As…" workflows where the caller picks the target file path.
    /// If `destination` already exists as a file, it is atomically replaced only after the new
    /// archive has been completely written and flushed.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::InvalidEnding`] if `destination` does not end with `.hashed`,
    /// [`BulkHashError::PathNotFound`] / [`BulkHashError::NotADirectory`] if the parent folder is
    /// missing or invalid, [`BulkHashError::NotAFile`] if `destination` is an existing directory,
    /// [`BulkHashError::UnsupportedVersion`], or I/O / serialization errors.
    pub fn save_file_to_path(
        destination: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
    ) -> Result<PathBuf, BulkHashError> {
        Self::save_file_to_path_with_options(destination, json, meta, &SaveOptions::new())
    }

    /// Saves a snapshot atomically to the exact `.hashed` file path `destination` using unified
    /// [`SaveOptions`] (combining ZIP/payload compression level and optional AES-256-GCM
    /// encryption).
    ///
    /// If `destination` already exists as a file, it is atomically replaced only after the new
    /// archive has been completely written and flushed; on error, any pre-existing file remains
    /// untouched.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::InvalidEnding`], [`BulkHashError::PathNotFound`],
    /// [`BulkHashError::NotADirectory`], [`BulkHashError::NotAFile`],
    /// [`BulkHashError::UnsupportedVersion`], encryption errors, or I/O / serialization errors.
    pub fn save_file_to_path_with_options(
        destination: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
        options: &SaveOptions,
    ) -> Result<PathBuf, BulkHashError> {
        Ok(Self::save_snapshot_to_path_with_options(destination, json, meta, options)?.path)
    }

    /// Saves a snapshot atomically to `destination` using [`SaveOptions`] and returns the written
    /// path, effective [`MetaData`] persisted in `meta.json`, and plaintext `tree.json` SHA-256
    /// digest without re-serializing the tree.
    pub fn save_snapshot_to_path_with_options(
        destination: impl AsRef<Path>,
        json: &DirectoryNode,
        meta: &MetaData,
        options: &SaveOptions,
    ) -> Result<SavedSnapshotArchive, BulkHashError> {
        options.validate()?;
        if meta.get_version() != CURRENT_FORMAT_VERSION {
            return Err(BulkHashError::UnsupportedVersion(meta.get_version()));
        }

        let dest_ref = destination.as_ref();
        let (dest_parent, dest_display) = Self::validate_destination_path(dest_ref)?;

        let (effective_meta, tree_hash) = Self::write_and_replace_atomic(
            dest_parent,
            dest_ref,
            &dest_display,
            json,
            meta,
            options.compression(),
            options.encryption(),
        )?;

        Ok(SavedSnapshotArchive {
            path: dest_ref.to_path_buf(),
            meta: effective_meta,
            tree_hash,
        })
    }

    fn save_file_internal(
        folder_path: &Path,
        json: &DirectoryNode,
        meta: &MetaData,
        compression: CompressionLevel,
        encryption: Option<&EncryptionOptions>,
    ) -> Result<PathBuf, BulkHashError> {
        Ok(Self::save_snapshot_internal(folder_path, json, meta, compression, encryption)?.path)
    }

    fn save_snapshot_internal(
        folder_path: &Path,
        json: &DirectoryNode,
        meta: &MetaData,
        compression: CompressionLevel,
        encryption: Option<&EncryptionOptions>,
    ) -> Result<SavedSnapshotArchive, BulkHashError> {
        let folder_display = folder_path.to_string_lossy().into_owned();

        let exists = folder_path
            .try_exists()
            .map_err(|err| BulkHashError::from_io(err, folder_display.clone()))?;

        if !exists {
            return Err(BulkHashError::PathNotFound(folder_display));
        }

        if !folder_path.is_dir() {
            return Err(BulkHashError::NotADirectory(folder_display));
        }

        if meta.get_version() != CURRENT_FORMAT_VERSION {
            return Err(BulkHashError::UnsupportedVersion(meta.get_version()));
        }

        if let Some(opts) = encryption {
            opts.validate()?;
        }

        let (staged_path, effective_meta, tree_hash) =
            Self::write_archive_staged(folder_path, json, meta, compression, encryption)?;
        let base_stem = format!(
            "{}-{}",
            Self::sanitize_filename_component(meta.get_current_os()),
            meta.get_filename_timestamp()
        );

        match Self::place_staged_archive_unique(folder_path, &base_stem, &staged_path) {
            Ok(output_path) => Ok(SavedSnapshotArchive {
                path: output_path,
                meta: effective_meta,
                tree_hash,
            }),
            Err(err) => {
                let _ = fs::remove_file(&staged_path);
                Err(err)
            }
        }
    }

    /// Inspects a `.hashed` archive's format version, encryption status, compression metadata,
    /// and entry list without reading, decrypting, or deserializing `tree.json` / `tree.enc`.
    ///
    /// # Errors
    ///
    /// Returns an error if the file does not exist, has an invalid extension, is not a valid ZIP
    /// archive, has a missing/corrupted `meta.json`, or has invalid encryption/compression
    /// parameters in a supported format version.
    pub fn inspect_version(path: impl AsRef<Path>) -> Result<ArchiveVersionInfo, BulkHashError> {
        let probed = Self::open_and_probe_archive(path.as_ref())?;
        Self::build_version_info(&probed, &BUILTIN_MIGRATION_REGISTRY)
    }

    /// Probes version compatibility, ZIP compression statistics, and (when supported) parsed
    /// `meta.json` + `hash.sha256` metadata in a **single** archive open pass.
    pub fn inspect_archive(path: impl AsRef<Path>) -> Result<InspectedArchive, BulkHashError> {
        let mut probed = Self::open_and_probe_archive(path.as_ref())?;
        let registry = &*BUILTIN_MIGRATION_REGISTRY;
        let version_info = Self::build_version_info(&probed, registry)?;
        let compression_stats = Self::build_compression_stats(&mut probed, registry)?;
        let metadata = if version_info.is_supported() {
            Some(Self::build_metadata_info(probed, registry)?)
        } else {
            None
        };
        Ok(InspectedArchive {
            version_info,
            compression_stats,
            metadata,
        })
    }

    fn build_version_info(
        probed: &ProbedArchive,
        registry: &MigrationRegistry,
    ) -> Result<ArchiveVersionInfo, BulkHashError> {
        let compatibility = registry.check_compatibility(probed.version);

        let encryption = if probed.encrypted {
            if compatibility.is_supported() {
                if probed.version < FORMAT_VERSION_V3 {
                    return Err(BulkHashError::FileIsCorrupted(format!(
                        "{}: encryption is not supported in format version {}",
                        probed.path_display, probed.version
                    )));
                }
                let enc_val = probed.meta_value.get("encryption").ok_or_else(|| {
                    BulkHashError::InvalidEncryptionParameters(format!(
                        "{}: encrypted snapshot is missing 'encryption' metadata",
                        probed.path_display
                    ))
                })?;
                Some(parse_encryption_metadata(enc_val)?)
            } else {
                probed
                    .meta_value
                    .get("encryption")
                    .and_then(|val| parse_encryption_metadata(val).ok())
            }
        } else {
            None
        };

        let compression =
            Self::extract_compression_metadata(&probed.meta_value, compatibility.is_supported())?;

        Ok(ArchiveVersionInfo {
            version: probed.version,
            current_version: CURRENT_FORMAT_VERSION,
            compatibility,
            encrypted: probed.encrypted,
            encryption,
            compression,
            entries: probed.entries.clone(),
        })
    }

    /// Inspects a `.hashed` archive's declared compression metadata and actual ZIP central
    /// directory byte statistics without decompressing or decrypting `tree.json` / `tree.enc`.
    ///
    /// Works on both unencrypted and password-encrypted snapshots without requiring a password.
    ///
    /// # Errors
    ///
    /// Returns an error if the file does not exist, has an invalid extension, is not a valid ZIP
    /// archive, has a missing/corrupted `meta.json`, or has invalid compression metadata in a
    /// supported format version.
    pub fn inspect_compression(
        path: impl AsRef<Path>,
    ) -> Result<ArchiveCompressionStats, BulkHashError> {
        let mut probed = Self::open_and_probe_archive(path.as_ref())?;
        Self::build_compression_stats(&mut probed, &BUILTIN_MIGRATION_REGISTRY)
    }

    fn build_compression_stats(
        probed: &mut ProbedArchive,
        registry: &MigrationRegistry,
    ) -> Result<ArchiveCompressionStats, BulkHashError> {
        let compatibility = registry.check_compatibility(probed.version);
        let declared =
            Self::extract_compression_metadata(&probed.meta_value, compatibility.is_supported())?;

        let primary_tree_entry = if probed.encrypted {
            ENCRYPTED_TREE_ENTRY
        } else {
            "tree.json"
        };

        let mut total_compressed_bytes = 0u64;
        let mut total_uncompressed_bytes = 0u64;
        let mut tree_zip_method = None;
        let mut tree_compressed_bytes = None;
        let mut tree_uncompressed_bytes = None;

        for idx in 0..probed.archive.len() {
            let entry = probed.archive.by_index_raw(idx)?;
            let compressed = entry.compressed_size();
            let uncompressed = entry.size();
            total_compressed_bytes = total_compressed_bytes.saturating_add(compressed);
            total_uncompressed_bytes = total_uncompressed_bytes.saturating_add(uncompressed);

            if entry.name()?.as_ref() == primary_tree_entry {
                tree_zip_method = ArchiveCompressionMethod::from_zip_method(entry.compression());
                tree_compressed_bytes = Some(compressed);
                tree_uncompressed_bytes = Some(uncompressed);
            }
        }

        Ok(ArchiveCompressionStats {
            declared,
            tree_zip_method,
            archive_file_size: probed.archive_file_size,
            total_compressed_bytes,
            total_uncompressed_bytes,
            tree_compressed_bytes,
            tree_uncompressed_bytes,
            encrypted: probed.encrypted,
        })
    }

    /// Returns `true` if the `.hashed` snapshot at `path` is password-encrypted, without requiring
    /// a password or reading `tree.json` / `tree.enc`.
    ///
    /// # Errors
    ///
    /// Propagates inspection errors from [`Self::inspect_version`].
    pub fn is_encrypted(path: impl AsRef<Path>) -> Result<bool, BulkHashError> {
        Ok(Self::inspect_version(path)?.is_encrypted())
    }

    /// Reads and validates a `.hashed` archive's `meta.json` and `hash.sha256` without reading,
    /// decompressing, or decrypting `tree.json` / `tree.enc`.
    ///
    /// Works on unencrypted v1/v2/v3 archives as well as password-encrypted v3 archives without
    /// requiring a password, making it ideal for fast pre-comparison compatibility checks.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::UnsupportedVersion`] if the archive version is outside the
    /// supported range, [`BulkHashError::FileIsCorrupted`] if required archive entries are missing
    /// or malformed, or I/O / ZIP / JSON errors.
    pub fn inspect_metadata(path: impl AsRef<Path>) -> Result<ArchiveMetadataInfo, BulkHashError> {
        let probed = Self::open_and_probe_archive(path.as_ref())?;
        Self::build_metadata_info(probed, &BUILTIN_MIGRATION_REGISTRY)
    }

    fn validate_supported_archive_structure(
        probed: &ProbedArchive,
        registry: &MigrationRegistry,
    ) -> Result<(), BulkHashError> {
        if probed.version < registry.min_supported_version()
            || probed.version > registry.target_version()
        {
            return Err(BulkHashError::UnsupportedVersion(probed.version));
        }

        let required_entries =
            required_entries_for_archive(probed.version, probed.encrypted).ok_or_else(|| {
                BulkHashError::FileIsCorrupted(format!(
                    "{}: encryption is not supported in format version {}",
                    probed.path_display, probed.version
                ))
            })?;
        Self::validate_required_entries(&probed.entries, required_entries, &probed.path_display)?;

        if probed.encrypted && probed.entries.iter().any(|name| name == "tree.json") {
            return Err(BulkHashError::FileIsCorrupted(format!(
                "{}: encrypted archive must not contain plaintext 'tree.json'",
                probed.path_display
            )));
        }
        if !probed.encrypted && probed.entries.iter().any(|name| name == ENCRYPTED_TREE_ENTRY) {
            return Err(BulkHashError::FileIsCorrupted(format!(
                "{}: unencrypted archive must not contain '{ENCRYPTED_TREE_ENTRY}'",
                probed.path_display
            )));
        }

        let _ = Self::extract_compression_metadata(&probed.meta_value, true)?;
        Ok(())
    }

    pub(crate) fn normalize_missing_local_time_obj(
        meta_obj: &mut serde_json::Map<String, Value>,
    ) -> bool {
        let needs_local_time = meta_obj
            .get("local_time")
            .is_none_or(|val| val.is_null() || val.as_str().is_some_and(str::is_empty));
        if needs_local_time
            && let Some(date_str) = meta_obj.get("date_utc").and_then(Value::as_str)
            && let Ok(parsed) = DateTime::parse_from_rfc3339(date_str)
        {
            let derived = parsed
                .with_timezone(&Utc)
                .with_timezone(&Local)
                .to_rfc3339_opts(SecondsFormat::Secs, true);
            meta_obj.insert(String::from("local_time"), Value::String(derived));
            return true;
        }
        false
    }

    fn normalize_missing_local_time(meta_value: &mut Value) {
        if let Some(meta_obj) = meta_value.as_object_mut() {
            let _ = Self::normalize_missing_local_time_obj(meta_obj);
        }
    }

    fn build_metadata_info(
        mut probed: ProbedArchive,
        registry: &MigrationRegistry,
    ) -> Result<ArchiveMetadataInfo, BulkHashError> {
        Self::validate_supported_archive_structure(&probed, registry)?;

        if probed.encrypted {
            let enc_val = probed.meta_value.get("encryption").ok_or_else(|| {
                BulkHashError::InvalidEncryptionParameters(format!(
                    "{}: encrypted snapshot is missing 'encryption' metadata",
                    probed.path_display
                ))
            })?;
            let _ = parse_encryption_metadata(enc_val)?;
        }

        let archive_hash = Self::read_expected_hash(&mut probed.archive, &probed.path_display)?;
        Self::normalize_missing_local_time(&mut probed.meta_value);

        let meta: MetaData = serde_json::from_value(probed.meta_value)?;
        let needs_migration = probed.version < CURRENT_FORMAT_VERSION;

        Ok(ArchiveMetadataInfo {
            meta,
            archive_hash,
            version: probed.version,
            encrypted: probed.encrypted,
            needs_migration,
        })
    }

    /// Opens an unencrypted `.hashed` snapshot, verifying integrity and transparently migrating
    /// older supported format versions in memory to [`CURRENT_FORMAT_VERSION`].
    ///
    /// If the snapshot is encrypted, returns [`BulkHashError::PasswordRequired`]; call
    /// [`Self::open_file_with_password`] to unlock it.
    ///
    /// # Errors
    ///
    /// Returns an error if the file is missing, invalid, corrupted, tampered with, encrypted
    /// without a password, uses an unsupported format version, or fails migration.
    pub fn open_file(path: impl AsRef<Path>) -> Result<BulkHashFileStruct, BulkHashError> {
        Self::open_file_internal(path.as_ref(), None)
    }

    /// Opens a `.hashed` snapshot using `password` to decrypt `tree.enc` when the archive is
    /// encrypted (or opens normally if the archive is unencrypted).
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::EmptyPassword`], [`BulkHashError::DecryptionFailed`],
    /// [`BulkHashError::InvalidEncryptionParameters`], [`BulkHashError::HashMismatch`],
    /// [`BulkHashError::UnsupportedVersion`], or I/O / corruption errors.
    pub fn open_file_with_password(
        path: impl AsRef<Path>,
        password: &str,
    ) -> Result<BulkHashFileStruct, BulkHashError> {
        if password.is_empty() {
            return Err(BulkHashError::EmptyPassword);
        }
        Self::open_file_internal(path.as_ref(), Some(password))
    }

    /// Encrypts an existing unencrypted `.hashed` snapshot (`source`) with AES-256-GCM + Argon2id
    /// and writes the encrypted v3 archive atomically to `destination` (safe even when `source`
    /// and `destination` refer to the same path).
    ///
    /// Older unencrypted v1/v2 snapshots are verified and upgraded to [`CURRENT_FORMAT_VERSION`]
    /// as part of the operation; the returned [`MigrationReport`] records any format upgrade.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::PasswordRequired`] if `source` is already encrypted (use
    /// [`Self::reencrypt_file`] to rotate passwords), or validation / I/O / encryption errors.
    pub fn encrypt_file(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
        options: &EncryptionOptions,
    ) -> Result<MigrationReport, BulkHashError> {
        options.validate()?;

        let source_ref = source.as_ref();
        let dest_ref = destination.as_ref();
        let (dest_parent, dest_display) = Self::validate_destination_path(dest_ref)?;

        let loaded = Self::open_file(source_ref)?;
        let report = loaded
            .get_migration()
            .cloned()
            .unwrap_or_else(|| MigrationReport::up_to_date(CURRENT_FORMAT_VERSION));
        let compression =
            Self::resolve_compression_for_encryption(loaded.get_compression_level(), options);

        let _ = Self::write_and_replace_atomic(
            dest_parent,
            dest_ref,
            &dest_display,
            loaded.get_tree(),
            loaded.get_meta(),
            compression,
            Some(options),
        )?;

        Ok(report)
    }

    /// Decrypts an encrypted `.hashed` snapshot (`source`) using `password` and writes an
    /// unencrypted v3 archive atomically to `destination` (safe even when `source` and
    /// `destination` refer to the same path), preserving the archive's compression level.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotEncrypted`] if `source` is not encrypted,
    /// [`BulkHashError::EmptyPassword`] / [`BulkHashError::DecryptionFailed`] on invalid
    /// credentials or tampering, or validation / I/O errors.
    pub fn decrypt_file(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
        password: &str,
    ) -> Result<MigrationReport, BulkHashError> {
        let source_ref = source.as_ref();
        let dest_ref = destination.as_ref();
        let (dest_parent, dest_display) = Self::validate_destination_path(dest_ref)?;

        let loaded = Self::open_encrypted_file_internal(source_ref, password)?;
        if !loaded.is_encrypted() {
            return Err(BulkHashError::SnapshotNotEncrypted(
                source_ref.to_string_lossy().into_owned(),
            ));
        }

        let report = loaded
            .get_migration()
            .cloned()
            .unwrap_or_else(|| MigrationReport::up_to_date(CURRENT_FORMAT_VERSION));
        let compression = loaded.get_compression_level().unwrap_or_default();

        let _ = Self::write_and_replace_atomic(
            dest_parent,
            dest_ref,
            &dest_display,
            loaded.get_tree(),
            loaded.get_meta(),
            compression,
            None,
        )?;

        Ok(report)
    }

    /// Re-encrypts an encrypted `.hashed` snapshot (`source`) with a new password and/or updated
    /// KDF/compression settings (`new_options`), generating a fresh random salt and nonce and
    /// writing atomically to `destination` (safe even when `source` and `destination` refer to
    /// the same path).
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::SnapshotNotEncrypted`] if `source` is not encrypted,
    /// [`BulkHashError::EmptyPassword`] / [`BulkHashError::DecryptionFailed`] if
    /// `current_password` is wrong or the archive is tampered, or validation / I/O errors.
    pub fn reencrypt_file(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
        current_password: &str,
        new_options: &EncryptionOptions,
    ) -> Result<MigrationReport, BulkHashError> {
        new_options.validate()?;

        let source_ref = source.as_ref();
        let dest_ref = destination.as_ref();
        let (dest_parent, dest_display) = Self::validate_destination_path(dest_ref)?;

        let loaded = Self::open_encrypted_file_internal(source_ref, current_password)?;
        if !loaded.is_encrypted() {
            return Err(BulkHashError::SnapshotNotEncrypted(
                source_ref.to_string_lossy().into_owned(),
            ));
        }

        let report = loaded
            .get_migration()
            .cloned()
            .unwrap_or_else(|| MigrationReport::up_to_date(CURRENT_FORMAT_VERSION));
        let compression =
            Self::resolve_compression_for_encryption(loaded.get_compression_level(), new_options);

        let _ = Self::write_and_replace_atomic(
            dest_parent,
            dest_ref,
            &dest_display,
            loaded.get_tree(),
            loaded.get_meta(),
            compression,
            Some(new_options),
        )?;

        Ok(report)
    }

    /// Rewrites an existing unencrypted `.hashed` snapshot (`source`) at the specified
    /// [`CompressionLevel`] and writes the result atomically to `destination` (safe even when
    /// `source` and `destination` refer to the same path).
    ///
    /// Older unencrypted v1/v2 snapshots are verified and upgraded to [`CURRENT_FORMAT_VERSION`]
    /// as part of the operation; the returned [`MigrationReport`] records any format upgrade.
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::PasswordRequired`] if `source` is encrypted (use
    /// [`Self::recompress_file_with_password`]), or validation / I/O / corruption errors.
    pub fn recompress_file(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
        compression: CompressionLevel,
    ) -> Result<MigrationReport, BulkHashError> {
        Self::recompress_file_with_password(source, destination, compression, None)
    }

    /// Password-aware counterpart to [`Self::recompress_file`] supporting both unencrypted and
    /// AES-256-GCM encrypted `.hashed` snapshots.
    ///
    /// For encrypted archives, preserves the password and Argon2id KDF parameters, generates a
    /// brand-new CSPRNG salt and nonce, and updates the inner payload compression to match
    /// `compression` ([`PayloadCompression::None`] when `compression == CompressionLevel::NONE`,
    /// otherwise [`PayloadCompression::Deflate`] at `compression.level()`).
    ///
    /// # Errors
    ///
    /// Returns [`BulkHashError::PasswordRequired`], [`BulkHashError::EmptyPassword`],
    /// [`BulkHashError::DecryptionFailed`], or validation / I/O / corruption errors.
    pub fn recompress_file_with_password(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
        compression: CompressionLevel,
        password: Option<&str>,
    ) -> Result<MigrationReport, BulkHashError> {
        let source_ref = source.as_ref();
        let dest_ref = destination.as_ref();
        let (dest_parent, dest_display) = Self::validate_destination_path(dest_ref)?;

        let loaded = Self::open_file_internal(source_ref, password)?;
        let report = loaded
            .get_migration()
            .cloned()
            .unwrap_or_else(|| MigrationReport::up_to_date(CURRENT_FORMAT_VERSION));

        let encryption = if let Some(enc_meta) = loaded.get_encryption() {
            let Some(pwd) = password else {
                return Err(BulkHashError::PasswordRequired(
                    source_ref.to_string_lossy().into_owned(),
                ));
            };
            let target_payload_compression = if compression.is_uncompressed() {
                PayloadCompression::None
            } else {
                PayloadCompression::Deflate
            };
            let opts = EncryptionOptions::new(pwd)?
                .with_kdf_params(enc_meta.kdf_params)?
                .with_payload_compression(target_payload_compression);
            Some(opts)
        } else {
            None
        };

        let _ = Self::write_and_replace_atomic(
            dest_parent,
            dest_ref,
            &dest_display,
            loaded.get_tree(),
            loaded.get_meta(),
            compression,
            encryption.as_ref(),
        )?;

        Ok(report)
    }

    /// Migrates `source` to [`CURRENT_FORMAT_VERSION`] and writes the upgraded `.hashed` archive
    /// atomically to `destination`.
    ///
    /// If `source` is already at [`CURRENT_FORMAT_VERSION`], writes a verified copy to
    /// `destination` (or acts as a no-op if `source` and `destination` refer to the same file)
    /// and returns an up-to-date [`MigrationReport`].
    ///
    /// # Errors
    ///
    /// Returns an error if `source` fails validation/migration, is encrypted without a password
    /// (use [`Self::migrate_file_with_password`]), or `destination` is invalid.
    pub fn migrate_file(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
    ) -> Result<MigrationReport, BulkHashError> {
        Self::migrate_file_with_password(source, destination, None)
    }

    /// Password-aware counterpart to [`Self::migrate_file`] that preserves encryption and
    /// compression settings on password-protected archives (generating a fresh salt and nonce if
    /// written).
    ///
    /// # Errors
    ///
    /// Returns an error if `source` fails validation/decryption/migration or `destination` is
    /// invalid.
    pub fn migrate_file_with_password(
        source: impl AsRef<Path>,
        destination: impl AsRef<Path>,
        password: Option<&str>,
    ) -> Result<MigrationReport, BulkHashError> {
        let source_ref = source.as_ref();
        let dest_ref = destination.as_ref();
        let (dest_parent, dest_display) = Self::validate_destination_path(dest_ref)?;

        let loaded = Self::open_file_internal(source_ref, password)?;
        let report = loaded
            .get_migration()
            .cloned()
            .unwrap_or_else(|| MigrationReport::up_to_date(CURRENT_FORMAT_VERSION));

        if !report.was_migrated() && Self::is_same_existing_file(source_ref, dest_ref) {
            return Ok(report);
        }

        let preserved_encryption = Self::preserve_encryption_options(&loaded, password)?;
        let preserved_compression = loaded.get_compression_level().unwrap_or_default();
        let _ = Self::write_and_replace_atomic(
            dest_parent,
            dest_ref,
            &dest_display,
            loaded.get_tree(),
            loaded.get_meta(),
            preserved_compression,
            preserved_encryption.as_ref(),
        )?;

        Ok(report)
    }

    /// Migrates a `.hashed` snapshot in place to [`CURRENT_FORMAT_VERSION`], optionally creating
    /// a non-clobbering `.v<N>.bak` backup of the original file before replacing it.
    ///
    /// If the archive is already at [`CURRENT_FORMAT_VERSION`], this verifies the archive and
    /// returns an up-to-date [`MigrationReport`] without rewriting the file or creating a backup.
    ///
    /// # Errors
    ///
    /// Returns an error if the archive fails validation/migration, is encrypted without a password
    /// (use [`Self::migrate_file_in_place_with_password`]), backup creation fails, or atomic
    /// replacement fails.
    pub fn migrate_file_in_place(
        path: impl AsRef<Path>,
        create_backup: bool,
    ) -> Result<MigrationReport, BulkHashError> {
        Self::migrate_file_in_place_with_password(path, create_backup, None)
    }

    /// Password-aware counterpart to [`Self::migrate_file_in_place`].
    ///
    /// # Errors
    ///
    /// Returns an error if the archive fails validation/decryption/migration, backup creation
    /// fails, or atomic replacement fails.
    pub fn migrate_file_in_place_with_password(
        path: impl AsRef<Path>,
        create_backup: bool,
        password: Option<&str>,
    ) -> Result<MigrationReport, BulkHashError> {
        let path_ref = path.as_ref();
        let path_display = path_ref.to_string_lossy().into_owned();

        let loaded = Self::open_file_internal(path_ref, password)?;
        let Some(report) = loaded.get_migration().cloned() else {
            return Ok(MigrationReport::up_to_date(CURRENT_FORMAT_VERSION));
        };

        let parent_dir = Self::resolve_parent_dir(path_ref);
        let preserved_encryption = Self::preserve_encryption_options(&loaded, password)?;
        let preserved_compression = loaded.get_compression_level().unwrap_or_default();
        let (staged_path, _, _) = Self::write_archive_staged(
            parent_dir,
            loaded.get_tree(),
            loaded.get_meta(),
            preserved_compression,
            preserved_encryption.as_ref(),
        )?;

        let backup_path = if create_backup {
            match Self::create_backup_file(path_ref, report.original_version()) {
                Ok(backup) => Some(backup),
                Err(err) => {
                    let _ = fs::remove_file(&staged_path);
                    return Err(err);
                }
            }
        } else {
            None
        };

        if let Err(err) = Self::replace_file_from_staged(&staged_path, path_ref, &path_display) {
            let _ = fs::remove_file(&staged_path);
            if let Some(ref backup) = backup_path {
                let _ = fs::remove_file(backup);
            }
            return Err(err);
        }

        Ok(match backup_path {
            Some(backup) => report.with_backup_path(backup),
            None => report,
        })
    }

    fn open_file_internal(
        path_ref: &Path,
        password: Option<&str>,
    ) -> Result<BulkHashFileStruct, BulkHashError> {
        Self::open_file_with_mode(path_ref, password, false)
    }

    fn open_encrypted_file_internal(
        path_ref: &Path,
        password: &str,
    ) -> Result<BulkHashFileStruct, BulkHashError> {
        Self::open_file_with_mode(path_ref, Some(password), true)
    }

    fn open_file_with_mode(
        path_ref: &Path,
        password: Option<&str>,
        require_encrypted: bool,
    ) -> Result<BulkHashFileStruct, BulkHashError> {
        let mut probed = Self::open_and_probe_archive(path_ref)?;
        let registry = &*BUILTIN_MIGRATION_REGISTRY;

        Self::validate_supported_archive_structure(&probed, registry)?;

        if probed.encrypted {
            let enc_val = probed.meta_value.get("encryption").ok_or_else(|| {
                BulkHashError::InvalidEncryptionParameters(format!(
                    "{}: encrypted snapshot is missing 'encryption' metadata",
                    probed.path_display
                ))
            })?;
            let enc_meta = parse_encryption_metadata(enc_val)?;

            let Some(pwd) = password else {
                return Err(BulkHashError::PasswordRequired(probed.path_display));
            };
            if pwd.is_empty() {
                return Err(BulkHashError::EmptyPassword);
            }

            let expected_hash =
                Self::read_expected_hash(&mut probed.archive, &probed.path_display)?;
            let ciphertext = Self::read_entry_bounded(
                &mut probed.archive,
                ENCRYPTED_TREE_ENTRY,
                MAX_ENCRYPTED_TREE_BYTES,
                &probed.path_display,
            )?;
            drop(probed.archive);

            // Verify ciphertext digest BEFORE Argon2id so on-disk corruption fails fast and
            // reports `HashMismatch` rather than misleadingly blaming the password.
            let actual_ciphertext_hash = HashAlgorithm::Sha256.get_hash_from_bytes(&ciphertext);
            if !expected_hash.eq_ignore_ascii_case(&actual_ciphertext_hash) {
                return Err(BulkHashError::HashMismatch {
                    expected: expected_hash,
                    actual: actual_ciphertext_hash,
                });
            }

            let aad = build_tree_aad(probed.version, &probed.meta_bytes);
            drop(probed.meta_bytes);
            if (probed.version == CURRENT_FORMAT_VERSION || probed.version == FORMAT_VERSION_V2)
                && enc_meta.payload_compression == PayloadCompression::Deflate
            {
                let compressed = decrypt_owned_tree_ciphertext_in_place(
                    ciphertext,
                    pwd,
                    &enc_meta,
                    &aad,
                    MAX_TREE_BYTES,
                    &probed.path_display,
                )?;
                drop(aad);
                let (tree, plaintext_hash) = Self::stream_parse_deflated_tree(
                    compressed.as_slice(),
                    MAX_TREE_BYTES,
                    &probed.path_display,
                )?;
                drop(compressed);
                Self::finalize_loaded_tree(
                    probed.version,
                    probed.meta_value,
                    tree,
                    plaintext_hash,
                    registry,
                )
            } else {
                let tree_bytes = decrypt_owned_tree_payload(
                    ciphertext,
                    pwd,
                    &enc_meta,
                    &aad,
                    MAX_TREE_BYTES,
                    &probed.path_display,
                )?;
                drop(aad);
                let plaintext_hash = HashAlgorithm::Sha256.get_hash_from_bytes(&tree_bytes);

                Self::finalize_loaded_snapshot(
                    probed.version,
                    probed.meta_value,
                    &tree_bytes,
                    plaintext_hash,
                    registry,
                )
            }
        } else if require_encrypted {
            Err(BulkHashError::SnapshotNotEncrypted(probed.path_display))
        } else {
            let expected_hash =
                Self::read_expected_hash(&mut probed.archive, &probed.path_display)?;
            drop(probed.meta_bytes);

            if probed.version == CURRENT_FORMAT_VERSION || probed.version == FORMAT_VERSION_V2 {
                // Pass 1: stream-hash `tree.json` in 64 KiB chunks to enforce `MAX_TREE_BYTES`
                // and verify integrity without buffering up to 512 MiB in RAM.
                let actual_hash = Self::hash_entry_bounded(
                    &mut probed.archive,
                    "tree.json",
                    MAX_TREE_BYTES,
                    &probed.path_display,
                )?;
                if !expected_hash.eq_ignore_ascii_case(&actual_hash) {
                    return Err(BulkHashError::HashMismatch {
                        expected: expected_hash,
                        actual: actual_hash,
                    });
                }

                // Pass 2: stream-parse `DirectoryNode` directly from the ZIP entry reader.
                let tree = {
                    let entry = probed.archive.by_name("tree.json")?;
                    let reader = BufReader::with_capacity(64 * 1024, entry.take(MAX_TREE_BYTES + 1));
                    DirectoryNode::from_json_reader(reader)?
                };
                drop(probed.archive);

                Self::finalize_loaded_tree(
                    probed.version,
                    probed.meta_value,
                    tree,
                    actual_hash,
                    registry,
                )
            } else {
                let tree_bytes = Self::read_entry_bounded(
                    &mut probed.archive,
                    "tree.json",
                    MAX_TREE_BYTES,
                    &probed.path_display,
                )?;
                drop(probed.archive);

                let actual_hash = HashAlgorithm::Sha256.get_hash_from_bytes(&tree_bytes);
                if !expected_hash.eq_ignore_ascii_case(&actual_hash) {
                    return Err(BulkHashError::HashMismatch {
                        expected: expected_hash,
                        actual: actual_hash,
                    });
                }

                Self::finalize_loaded_snapshot(
                    probed.version,
                    probed.meta_value,
                    &tree_bytes,
                    actual_hash,
                    registry,
                )
            }
        }
    }

    fn hash_entry_bounded(
        archive: &mut ZipArchive<BufReader<File>>,
        entry_name: &str,
        max_bytes: u64,
        archive_path: &str,
    ) -> Result<String, BulkHashError> {
        use sha2::{Digest, Sha256};

        let mut entry = archive.by_name(entry_name)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; 64 * 1024].into_boxed_slice();
        let mut total = 0u64;

        loop {
            let n = entry
                .read(&mut buf)
                .map_err(|err| BulkHashError::from_io(err, archive_path))?;
            if n == 0 {
                break;
            }
            total = total.saturating_add(n as u64);
            if total > max_bytes {
                return Err(BulkHashError::FileIsCorrupted(format!(
                    "{archive_path}: entry '{entry_name}' exceeds maximum allowed size"
                )));
            }
            hasher.update(&buf[..n]);
        }

        Ok(hex::encode(hasher.finalize()))
    }

    fn stream_parse_deflated_tree(
        compressed: &[u8],
        max_plaintext_bytes: u64,
        source_label: &str,
    ) -> Result<(DirectoryNode, String), BulkHashError> {
        use flate2::read::DeflateDecoder;
        use sha2::{Digest, Sha256};

        struct BoundedHashingReader<R> {
            inner: R,
            hasher: Sha256,
            total: u64,
            max_bytes: u64,
            exceeded: bool,
        }

        impl<R: Read> Read for BoundedHashingReader<R> {
            fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
                let n = self.inner.read(buf)?;
                if n > 0 {
                    self.total = self.total.saturating_add(n as u64);
                    if self.total > self.max_bytes {
                        self.exceeded = true;
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "decompressed tree exceeds maximum allowed size",
                        ));
                    }
                    self.hasher.update(&buf[..n]);
                }
                Ok(n)
            }
        }

        let mut hashing = BoundedHashingReader {
            inner: DeflateDecoder::new(compressed),
            hasher: Sha256::new(),
            total: 0,
            max_bytes: max_plaintext_bytes,
            exceeded: false,
        };
        let tree = {
            let reader = BufReader::with_capacity(64 * 1024, &mut hashing);
            DirectoryNode::from_json_reader(reader)
        }
        .map_err(|err| {
            if hashing.exceeded {
                BulkHashError::FileIsCorrupted(format!(
                    "{source_label}: decompressed tree exceeds maximum allowed size"
                ))
            } else if err.is_io() {
                BulkHashError::FileIsCorrupted(format!(
                    "{source_label}: failed to decompress decrypted tree payload: {err}"
                ))
            } else {
                BulkHashError::JsonError(err)
            }
        })?;

        Ok((tree, hex::encode(hashing.hasher.finalize())))
    }

    fn finalize_loaded_tree(
        version: usize,
        mut meta_value: Value,
        tree: DirectoryNode,
        tree_hash: String,
        registry: &MigrationRegistry,
    ) -> Result<BulkHashFileStruct, BulkHashError> {
        if version == CURRENT_FORMAT_VERSION {
            Self::normalize_missing_local_time(&mut meta_value);
            let meta: MetaData = serde_json::from_value(meta_value)?;
            return Ok(BulkHashFileStruct::new(meta, tree, tree_hash));
        }

        let stub_tree = serde_json::json!({
            "name": tree.name.as_str(),
            "files": {},
            "sub_directories": {}
        });
        let mut payload = SnapshotPayload::new(version, meta_value, stub_tree);
        let report = registry.migrate(&mut payload)?;
        Self::normalize_missing_local_time(&mut payload.meta);
        let meta: MetaData = serde_json::from_value(payload.meta)?;
        Ok(BulkHashFileStruct::new(meta, tree, tree_hash).with_migration(report))
    }

    fn finalize_loaded_snapshot(
        version: usize,
        mut meta_value: Value,
        tree_bytes: &[u8],
        tree_hash: String,
        registry: &MigrationRegistry,
    ) -> Result<BulkHashFileStruct, BulkHashError> {
        // Fast path: archive is already at the latest format version — parse `DirectoryNode`
        // iteratively with zero `serde_json::Value` DOM allocation and no 128-level recursion cap.
        if version == CURRENT_FORMAT_VERSION {
            Self::normalize_missing_local_time(&mut meta_value);
            let meta: MetaData = serde_json::from_value(meta_value)?;
            let tree = DirectoryNode::from_json_slice(tree_bytes)?;
            return Ok(BulkHashFileStruct::new(meta, tree, tree_hash));
        }

        // Fast path for v2 -> v3: `V2ToV3Migration` does not rewrite `tree.json` entries, so we
        // can parse `DirectoryNode` iteratively and run metadata migration on a lightweight stub
        // tree object without allocating a multi-GiB `serde_json::Value` DOM!
        if version == FORMAT_VERSION_V2 {
            let tree = DirectoryNode::from_json_slice(tree_bytes)?;
            let stub_tree = serde_json::json!({
                "name": tree.name.as_str(),
                "files": {},
                "sub_directories": {}
            });
            let mut payload = SnapshotPayload::new(version, meta_value, stub_tree);
            let report = registry.migrate(&mut payload)?;
            Self::normalize_missing_local_time(&mut payload.meta);
            let meta: MetaData = serde_json::from_value(payload.meta)?;
            return Ok(BulkHashFileStruct::new(meta, tree, tree_hash).with_migration(report));
        }

        // Migration path for v1 (or custom versions): parse `Value` DOM, falling back to iterative
        // `DirectoryNode::from_json_slice` if a deep v1 tree (>= 64 levels) hits `serde_json`'s
        // recursion cap.
        match serde_json::from_slice::<Value>(tree_bytes) {
            Ok(tree_value) => {
                let mut payload = SnapshotPayload::new(version, meta_value, tree_value);
                let report = registry.migrate(&mut payload)?;
                Self::normalize_missing_local_time(&mut payload.meta);
                let meta: MetaData = serde_json::from_value(payload.meta)?;
                let tree: DirectoryNode = serde_json::from_value(payload.tree)?;
                if meta.get_version() != CURRENT_FORMAT_VERSION {
                    return Err(BulkHashError::MigrationFailed {
                        from_version: version,
                        to_version: CURRENT_FORMAT_VERSION,
                        reason: format!(
                            "post-migration metadata version is {} instead of {}",
                            meta.get_version(),
                            CURRENT_FORMAT_VERSION
                        ),
                    });
                }
                Ok(BulkHashFileStruct::new(meta, tree, tree_hash).with_migration(report))
            }
            Err(err) if err.is_syntax() => {
                let Ok(tree) = DirectoryNode::from_json_slice(tree_bytes) else {
                    return Err(BulkHashError::JsonError(err));
                };
                let counts = tree.summary_counts();
                if counts.hashed_file_count > 0 {
                    // Check whether every hashed file in the deep tree carries a known size so
                    // `total_size` backfill matches `V1ToV2Migration` semantics.
                    let mut all_hashed_have_size = true;
                    let mut stack = vec![&tree];
                    while let Some(node) = stack.pop() {
                        if node
                            .files
                            .values()
                            .any(|entry| entry.is_ok() && entry.size().is_none())
                        {
                            all_hashed_have_size = false;
                            break;
                        }
                        stack.extend(node.sub_directories.values());
                    }
                    if all_hashed_have_size
                        && let Some(obj) = meta_value.as_object_mut()
                        && obj.get("total_size").is_none_or(Value::is_null)
                    {
                        obj.insert(String::from("total_size"), Value::from(counts.hashed_size));
                    }
                }

                let stub_tree = serde_json::json!({
                    "name": tree.name.as_str(),
                    "files": {},
                    "sub_directories": {}
                });
                let mut payload = SnapshotPayload::new(version, meta_value, stub_tree);
                let report = registry.migrate(&mut payload)?;
                Self::normalize_missing_local_time(&mut payload.meta);
                let meta: MetaData = serde_json::from_value(payload.meta)?;
                Ok(BulkHashFileStruct::new(meta, tree, tree_hash).with_migration(report))
            }
            Err(err) => Err(BulkHashError::JsonError(err)),
        }
    }

    fn read_expected_hash(
        archive: &mut ZipArchive<BufReader<File>>,
        path_display: &str,
    ) -> Result<String, BulkHashError> {
        let hash_bytes =
            Self::read_entry_bounded(archive, "hash.sha256", MAX_HASH_BYTES, path_display)?;
        let hash_text = String::from_utf8(hash_bytes).map_err(|_| {
            BulkHashError::FileIsCorrupted(format!(
                "{path_display}: 'hash.sha256' is not valid UTF-8"
            ))
        })?;
        let trimmed = hash_text.trim().to_string();
        if trimmed.is_empty() {
            return Err(BulkHashError::FileIsCorrupted(format!(
                "{path_display}: 'hash.sha256' is empty"
            )));
        }
        Ok(trimmed)
    }

    fn preserve_encryption_options(
        loaded: &BulkHashFileStruct,
        password: Option<&str>,
    ) -> Result<Option<EncryptionOptions>, BulkHashError> {
        let Some(enc_meta) = loaded.get_encryption() else {
            return Ok(None);
        };
        let Some(pwd) = password else {
            return Err(BulkHashError::PasswordRequired(String::from(
                "encrypted snapshot",
            )));
        };
        let opts = EncryptionOptions::new(pwd)?
            .with_kdf_params(enc_meta.kdf_params)?
            .with_payload_compression(enc_meta.payload_compression);
        Ok(Some(opts))
    }

    const fn resolve_compression_for_encryption(
        existing: Option<CompressionLevel>,
        enc_options: &EncryptionOptions,
    ) -> CompressionLevel {
        match existing {
            Some(level) if level.is_uncompressed() => match enc_options.payload_compression() {
                PayloadCompression::None => CompressionLevel::NONE,
                PayloadCompression::Deflate => CompressionLevel::BALANCED,
            },
            Some(level) => level,
            None => CompressionLevel::BALANCED,
        }
    }

    fn extract_compression_metadata(
        meta_value: &Value,
        strict: bool,
    ) -> Result<Option<CompressionMetadata>, BulkHashError> {
        let Some(comp_val) = meta_value
            .as_object()
            .and_then(|obj| obj.get("compression"))
            .filter(|val| !val.is_null())
        else {
            return Ok(None);
        };

        if strict {
            Ok(Some(parse_compression_metadata(comp_val)?))
        } else {
            Ok(parse_compression_metadata(comp_val).ok())
        }
    }

    fn validate_destination_path(dest_ref: &Path) -> Result<(&Path, String), BulkHashError> {
        let dest_display = dest_ref.to_string_lossy().into_owned();
        Self::validate_hashed_extension(dest_ref, &dest_display)?;

        let dest_parent = Self::resolve_parent_dir(dest_ref);
        let parent_display = dest_parent.to_string_lossy().into_owned();
        let parent_exists = dest_parent
            .try_exists()
            .map_err(|err| BulkHashError::from_io(err, parent_display.clone()))?;
        if !parent_exists {
            return Err(BulkHashError::PathNotFound(parent_display));
        }
        if !dest_parent.is_dir() {
            return Err(BulkHashError::NotADirectory(parent_display));
        }

        let dest_exists = dest_ref
            .try_exists()
            .map_err(|err| BulkHashError::from_io(err, dest_display.clone()))?;
        if dest_exists && dest_ref.is_dir() {
            return Err(BulkHashError::NotAFile(dest_display));
        }

        Ok((dest_parent, dest_display))
    }

    fn open_and_probe_archive(path_ref: &Path) -> Result<ProbedArchive, BulkHashError> {
        let path_display = path_ref.to_string_lossy().into_owned();

        let exists = path_ref
            .try_exists()
            .map_err(|err| BulkHashError::from_io(err, path_display.clone()))?;

        if !exists {
            return Err(BulkHashError::FileNotFound(path_display));
        }

        if !path_ref.is_file() {
            return Err(BulkHashError::NotAFile(path_display));
        }

        Self::validate_hashed_extension(path_ref, &path_display)?;

        let file = File::open(path_ref)
            .map_err(|err| BulkHashError::from_io(err, path_display.clone()))?;
        let archive_file_size = file
            .metadata()
            .map_err(|err| BulkHashError::from_io(err, path_display.clone()))?
            .len();
        let reader = BufReader::new(file);

        let mut archive = ZipArchive::new(reader)?;
        if archive.len() > MAX_ARCHIVE_ENTRIES {
            return Err(BulkHashError::FileIsCorrupted(format!(
                "{path_display}: archive contains too many entries ({}, max {MAX_ARCHIVE_ENTRIES})",
                archive.len()
            )));
        }

        let mut seen_names = HashSet::with_capacity(archive.len());
        let mut entries = Vec::with_capacity(archive.len());
        for raw_name in archive.file_names() {
            let owned_name = raw_name?.into_owned();
            if !seen_names.insert(owned_name.clone()) {
                return Err(BulkHashError::FileIsCorrupted(format!(
                    "{path_display}: archive contains duplicate entry '{owned_name}'"
                )));
            }
            entries.push(owned_name);
        }

        if !entries.iter().any(|name| name == "meta.json") {
            return Err(BulkHashError::FileIsCorrupted(format!(
                "{path_display}: missing required entry 'meta.json'"
            )));
        }

        let meta_bytes =
            Self::read_entry_bounded(&mut archive, "meta.json", MAX_META_BYTES, &path_display)?;
        let meta_value: Value = serde_json::from_slice(&meta_bytes)?;
        let version = extract_format_version(&meta_value, &path_display)?;

        let encrypted = meta_value.as_object().is_some_and(|obj| {
            obj.get("encryption").is_some_and(|val| !val.is_null())
                || obj
                    .get("encrypted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
        });

        Ok(ProbedArchive {
            archive,
            archive_file_size,
            entries,
            meta_bytes,
            meta_value,
            version,
            encrypted,
            path_display,
        })
    }

    fn validate_hashed_extension(path_ref: &Path, path_display: &str) -> Result<(), BulkHashError> {
        let has_valid_ending = path_ref
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("hashed"));

        if !has_valid_ending {
            return Err(BulkHashError::InvalidEnding(path_display.to_owned()));
        }

        Ok(())
    }

    fn validate_required_entries(
        present_entries: &[String],
        required_entries: &[&str],
        path: &str,
    ) -> Result<(), BulkHashError> {
        for &required in required_entries {
            if !present_entries.iter().any(|name| name == required) {
                return Err(BulkHashError::FileIsCorrupted(format!(
                    "{path}: missing required entry '{required}'"
                )));
            }
        }

        Ok(())
    }

    fn sanitize_filename_component(raw: &str) -> String {
        let sanitized: String = raw
            .trim()
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        if sanitized.is_empty() {
            String::from("snapshot")
        } else {
            sanitized
        }
    }

    fn is_hard_link_unsupported(err: &io::Error) -> bool {
        if err.kind() == io::ErrorKind::Unsupported {
            return true;
        }
        #[cfg(unix)]
        if matches!(
            err.raw_os_error(),
            Some(libc::EXDEV | libc::EPERM | libc::EOPNOTSUPP | libc::ENOSYS | libc::EMLINK)
        ) {
            return true;
        }
        #[cfg(windows)]
        if matches!(err.raw_os_error(), Some(1 | 50)) {
            return true;
        }
        false
    }

    fn sync_directory_best_effort(dir: &Path) {
        #[cfg(unix)]
        if let Ok(dir_file) = File::open(dir) {
            let _ = dir_file.sync_all();
        }
        #[cfg(not(unix))]
        let _ = dir;
    }

    fn place_staged_archive_unique(
        folder_path: &Path,
        base_stem: &str,
        staged_path: &Path,
    ) -> Result<PathBuf, BulkHashError> {
        for attempt in 0..MAX_UNIQUE_PATH_ATTEMPTS {
            let file_name = if attempt == 0 {
                format!("{base_stem}.hashed")
            } else {
                format!("{base_stem}-{attempt}.hashed")
            };
            let candidate = folder_path.join(file_name);
            let candidate_display = candidate.to_string_lossy().into_owned();

            match fs::hard_link(staged_path, &candidate) {
                Ok(()) => {
                    let _ = fs::remove_file(staged_path);
                    Self::sync_directory_best_effort(folder_path);
                    return Ok(candidate);
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) if Self::is_hard_link_unsupported(&err) => {
                    // Fallback for filesystems without hard-link support (e.g. FAT32/exFAT/FUSE):
                    // atomically reserve `candidate` via `create_new(true)` (mode `0600` on Unix)
                    // so concurrent saves or dangling symlinks can never clobber an existing entry.
                    if fs::symlink_metadata(&candidate).is_ok() {
                        continue;
                    }
                    match Self::open_private_new_file(&candidate) {
                        Ok(reserved_file) => {
                            drop(reserved_file);
                            if let Err(rename_err) = fs::rename(staged_path, &candidate) {
                                let _ = fs::remove_file(&candidate);
                                return Err(BulkHashError::from_io(rename_err, candidate_display));
                            }
                            Self::sync_directory_best_effort(folder_path);
                            return Ok(candidate);
                        }
                        Err(open_err) if open_err.kind() == io::ErrorKind::AlreadyExists => {}
                        Err(open_err) => {
                            return Err(BulkHashError::from_io(open_err, candidate_display));
                        }
                    }
                }
                Err(err) => return Err(BulkHashError::from_io(err, candidate_display)),
            }
        }

        Err(BulkHashError::Io {
            path: Some(folder_path.to_string_lossy().into_owned()),
            source: io::Error::new(
                io::ErrorKind::AlreadyExists,
                "could not allocate a unique .hashed filename in target directory",
            ),
        })
    }

    fn write_archive_staged(
        parent_dir: &Path,
        json: &DirectoryNode,
        meta: &MetaData,
        compression: CompressionLevel,
        encryption: Option<&EncryptionOptions>,
    ) -> Result<(PathBuf, MetaData, String), BulkHashError> {
        let (temp_path, file) = Self::create_unique_temp_file(parent_dir)?;
        let temp_display = temp_path.to_string_lossy().into_owned();

        match Self::write_archive_to_file(file, json, meta, compression, encryption, &temp_display)
        {
            Ok((effective_meta, tree_hash)) => Ok((temp_path, effective_meta, tree_hash)),
            Err(err) => {
                let _ = fs::remove_file(&temp_path);
                Err(err)
            }
        }
    }

    fn write_archive_to_file(
        file: File,
        json: &DirectoryNode,
        meta: &MetaData,
        compression: CompressionLevel,
        encryption: Option<&EncryptionOptions>,
        output_display: &str,
    ) -> Result<(MetaData, String), BulkHashError> {
        let writer = BufWriter::new(file);
        let mut zip = ZipWriter::new(writer);

        let entry_options = compression.to_zip_file_options();
        let compression_meta = Some(compression.to_metadata());

        let (effective_meta, plaintext_tree_hash) = if let Some(enc_options) = encryption {
            let enc_meta = prepare_encryption_metadata_with_compression(enc_options, compression)?;
            let effective_meta = meta
                .clone()
                .with_encryption_metadata(Some(enc_meta.clone()))
                .with_compression_metadata(compression_meta);
            let meta_bytes = serde_json::to_vec(&effective_meta)?;

            let aad = build_tree_aad(effective_meta.get_version(), &meta_bytes);
            let (ciphertext, plaintext_hash) = encrypt_directory_tree_with_compression(
                json,
                enc_options,
                &enc_meta,
                &aad,
                compression,
            )?;
            drop(aad);
            let ciphertext_hash = HashAlgorithm::Sha256.get_hash_from_bytes(&ciphertext);

            zip.start_file("meta.json", entry_options)?;
            zip.write_all(&meta_bytes)
                .map_err(|err| BulkHashError::from_io(err, output_display))?;

            // Ciphertext is incompressible random bytes, so store `tree.enc` without wasting ZIP
            // DEFLATE CPU cycles (inner plaintext compression is handled before encryption).
            let stored_options =
                SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zip.start_file(ENCRYPTED_TREE_ENTRY, stored_options)?;
            zip.write_all(&ciphertext)
                .map_err(|err| BulkHashError::from_io(err, output_display))?;
            drop(ciphertext);

            zip.start_file("hash.sha256", entry_options)?;
            zip.write_all(ciphertext_hash.as_bytes())
                .map_err(|err| BulkHashError::from_io(err, output_display))?;

            (effective_meta, plaintext_hash)
        } else {
            let clean_meta = meta
                .clone()
                .with_encryption_metadata(None)
                .with_compression_metadata(compression_meta);
            zip.start_file("meta.json", entry_options)?;
            serde_json::to_writer(&mut zip, &clean_meta).map_err(|err| {
                if err.is_io() {
                    BulkHashError::from_io(err.into(), output_display)
                } else {
                    BulkHashError::JsonError(err)
                }
            })?;

            // Stream `tree.json` iteratively through a 64 KiB `BufWriter` into the hashing ZIP
            // compressor so millions of small JSON tokens are coalesced before CRC32/DEFLATE/SHA256.
            zip.start_file("tree.json", entry_options)?;
            let mut hashing_zip = Sha256HashingWriter::new(&mut zip);
            {
                let mut buffered_tree =
                    BufWriter::with_capacity(STREAM_WRITE_BUFFER_BYTES, &mut hashing_zip);
                json.write_json_to(&mut buffered_tree).map_err(|err| {
                    if err.is_io() {
                        BulkHashError::from_io(err.into(), output_display)
                    } else {
                        BulkHashError::JsonError(err)
                    }
                })?;
                buffered_tree
                    .flush()
                    .map_err(|err| BulkHashError::from_io(err, output_display))?;
            }
            let hash = hashing_zip.finalize_hex();

            zip.start_file("hash.sha256", entry_options)?;
            zip.write_all(hash.as_bytes())
                .map_err(|err| BulkHashError::from_io(err, output_display))?;

            (clean_meta, hash)
        };

        let mut writer = zip.finish()?;
        writer
            .flush()
            .map_err(|err| BulkHashError::from_io(err, output_display))?;
        let file = writer
            .into_inner()
            .map_err(|err| BulkHashError::from_io(err.into_error(), output_display))?;
        file.sync_all()
            .map_err(|err| BulkHashError::from_io(err, output_display))?;

        Ok((effective_meta, plaintext_tree_hash))
    }

    fn open_private_new_file(path: &Path) -> io::Result<File> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)
    }

    fn create_unique_temp_file(parent_dir: &Path) -> Result<(PathBuf, File), BulkHashError> {
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();

        for _ in 0..MAX_UNIQUE_PATH_ATTEMPTS {
            let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
            let candidate = parent_dir.join(format!(".bulkhash_staging_{pid}_{nanos}_{seq}.tmp"));
            match Self::open_private_new_file(&candidate) {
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
                "could not allocate a unique temporary file for archive write",
            ),
        })
    }

    fn create_backup_file(
        source_path: &Path,
        original_version: usize,
    ) -> Result<PathBuf, BulkHashError> {
        let parent_dir = Self::resolve_parent_dir(source_path);
        let file_name = source_path
            .file_name()
            .map_or_else(|| String::from("snapshot.hashed"), |n| n.to_string_lossy().into_owned());

        for attempt in 0..MAX_UNIQUE_PATH_ATTEMPTS {
            let backup_name = if attempt == 0 {
                format!("{file_name}.v{original_version}.bak")
            } else {
                format!("{file_name}.v{original_version}.bak.{attempt}")
            };
            let candidate = parent_dir.join(backup_name);
            let candidate_display = candidate.to_string_lossy().into_owned();

            match Self::open_private_new_file(&candidate) {
                Ok(mut dst_file) => {
                    let copy_res = (|| -> Result<(), BulkHashError> {
                        let mut src_file = File::open(source_path).map_err(|err| {
                            BulkHashError::from_io(err, source_path.to_string_lossy().into_owned())
                        })?;
                        io::copy(&mut src_file, &mut dst_file)
                            .map_err(|err| BulkHashError::from_io(err, candidate_display.clone()))?;
                        dst_file
                            .flush()
                            .map_err(|err| BulkHashError::from_io(err, candidate_display.clone()))?;
                        dst_file
                            .sync_all()
                            .map_err(|err| BulkHashError::from_io(err, candidate_display.clone()))?;
                        Ok(())
                    })();

                    if let Err(err) = copy_res {
                        drop(dst_file);
                        let _ = fs::remove_file(&candidate);
                        return Err(err);
                    }

                    return Ok(candidate);
                }
                Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
                Err(err) => return Err(BulkHashError::from_io(err, candidate_display)),
            }
        }

        Err(BulkHashError::Io {
            path: Some(source_path.to_string_lossy().into_owned()),
            source: io::Error::new(
                io::ErrorKind::AlreadyExists,
                "could not allocate a unique backup filename for migration",
            ),
        })
    }

    fn write_and_replace_atomic(
        dest_parent: &Path,
        destination: &Path,
        destination_display: &str,
        json: &DirectoryNode,
        meta: &MetaData,
        compression: CompressionLevel,
        encryption: Option<&EncryptionOptions>,
    ) -> Result<(MetaData, String), BulkHashError> {
        let (staged_path, effective_meta, tree_hash) =
            Self::write_archive_staged(dest_parent, json, meta, compression, encryption)?;
        if let Err(err) = Self::replace_file_from_staged(&staged_path, destination, destination_display)
        {
            let _ = fs::remove_file(&staged_path);
            return Err(err);
        }
        Ok((effective_meta, tree_hash))
    }

    fn replace_file_from_staged(
        staged_path: &Path,
        destination: &Path,
        destination_display: &str,
    ) -> Result<(), BulkHashError> {
        #[cfg(unix)]
        if let Ok(existing_meta) = fs::symlink_metadata(destination)
            && !existing_meta.file_type().is_symlink()
        {
            // Best-effort preserve existing permissions (e.g. `0600` or `0640`) across atomic
            // rename; ignore errors on filesystems without POSIX chmod support (e.g. FAT/exFAT).
            let _ = fs::set_permissions(staged_path, existing_meta.permissions());
        }

        // `std::fs::rename` uses atomic `rename(2)` on Unix and `MoveFileExW(..., MOVEFILE_REPLACE_EXISTING)`
        // on Windows, never stranding `destination` at a temporary rollback path if `staged_path` is locked.
        fs::rename(staged_path, destination)
            .map_err(|err| BulkHashError::from_io(err, destination_display))?;
        Self::sync_directory_best_effort(Self::resolve_parent_dir(destination));
        Ok(())
    }

    fn resolve_parent_dir(path: &Path) -> &Path {
        path.parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
    }

    fn is_same_existing_file(a: &Path, b: &Path) -> bool {
        match (fs::canonicalize(a), fs::canonicalize(b)) {
            (Ok(ca), Ok(cb)) => ca == cb,
            _ => false,
        }
    }

    fn read_entry_bounded(
        archive: &mut ZipArchive<BufReader<File>>,
        entry_name: &str,
        max_bytes: u64,
        archive_path: &str,
    ) -> Result<Vec<u8>, BulkHashError> {
        let entry = archive.by_name(entry_name)?;
        let initial_cap =
            usize::try_from(entry.size().min(max_bytes).min(MAX_ENTRY_PREALLOC_BYTES)).unwrap_or(0);
        let mut buf = Vec::with_capacity(initial_cap);
        entry
            .take(max_bytes.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|err| BulkHashError::from_io(err, archive_path))?;

        if (buf.len() as u64) > max_bytes {
            return Err(BulkHashError::FileIsCorrupted(format!(
                "{archive_path}: entry '{entry_name}' exceeds maximum allowed size"
            )));
        }

        Ok(buf)
    }
}

#[cfg(all(test, unix))]
mod unix_permission_tests {
    use super::FileManager;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn staging_backup_and_replace_protect_and_preserve_unix_permissions() {
        let dir = std::env::temp_dir().join(format!(
            "bulkhash-perm-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        ));
        fs::create_dir_all(&dir).expect("create temp test dir");

        let (staged_path, staged_file) =
            FileManager::create_unique_temp_file(&dir).expect("create staging file");
        let staged_mode = staged_file.metadata().expect("staged metadata").permissions().mode() & 0o777;
        assert_eq!(staged_mode, 0o600);
        drop(staged_file);

        let dest_path = dir.join("private.hashed");
        fs::write(&dest_path, b"original").expect("write destination");
        fs::set_permissions(&dest_path, Permissions::from_mode(0o640)).expect("chmod 0640");

        let backup_path =
            FileManager::create_backup_file(&dest_path, 1).expect("create backup file");
        let backup_mode = fs::metadata(&backup_path).expect("backup metadata").permissions().mode() & 0o777;
        assert_eq!(backup_mode, 0o600);

        FileManager::replace_file_from_staged(
            &staged_path,
            &dest_path,
            &dest_path.to_string_lossy(),
        )
        .expect("replace file from staged");
        let replaced_mode = fs::metadata(&dest_path).expect("replaced metadata").permissions().mode() & 0o777;
        assert_eq!(replaced_mode, 0o640);

        let _ = fs::remove_dir_all(&dir);
    }
}
