/** ISO-8601 UTC timestamp string serialized from Rust `chrono::DateTime<Utc>`. */
export type IsoDateTimeUtc = string;

/** Serialized representation of Rust's `std::time::Duration`. */
export interface RustDuration {
  secs: number;
  nanos: number;
}

/** Converts a Rust `Duration` object into total milliseconds. */
export function durationToMs(duration: RustDuration): number {
  return duration.secs * 1_000 + duration.nanos / 1_000_000;
}

/** Converts a non-negative millisecond value into a Rust `Duration` object. */
export function msToDuration(ms: number): RustDuration {
  const clamped = Number.isFinite(ms) && ms > 0 ? ms : 0;
  const secs = Math.floor(clamped / 1_000);
  const nanos = Math.round((clamped - secs * 1_000) * 1_000_000);
  if (nanos >= 1_000_000_000) {
    return { secs: secs + 1, nanos: nanos - 1_000_000_000 };
  }
  return { secs, nanos };
}

/** Machine-readable error kinds emitted by Rust's `BulkHashError::kind()`. */
export type BulkHashErrorKind =
  | "PathNotFound"
  | "FileNotFound"
  | "NotADirectory"
  | "NotAFile"
  | "PermissionDenied"
  | "InvalidEnding"
  | "InvalidFileExtension"
  | "DialogError"
  | "NotificationError"
  | "FileAssociationError"
  | "SettingsError"
  | "HashMismatch"
  | "UnsupportedAlgorithm"
  | "UnsupportedVersion"
  | "MigrationFailed"
  | "InvalidIgnorePattern"
  | "PasswordRequired"
  | "EmptyPassword"
  | "DecryptionFailed"
  | "EncryptionFailed"
  | "InvalidEncryptionParameters"
  | "InvalidCompressionLevel"
  | "SnapshotNotEncrypted"
  | "FileIsCorrupted"
  | "ScanCancelled"
  | "AppShuttingDown"
  | "ScanJobNotFound"
  | "SnapshotNotFound"
  | "DiffNotFound"
  | "InvalidArgument"
  | "Io"
  | "JsonError"
  | "ZipError"
  | "ThreadPoolError"
  | "TauriError"
  | (string & {});

/** Structured error object serialized by Rust's `BulkHashError`. */
export interface BulkHashIpcError {
  kind: BulkHashErrorKind;
  message: string;
}

/** Supported hash algorithms matching `core::hash_manager::HashAlgorithm`. */
export type HashAlgorithm =
  | "Sha256"
  | "Sha512"
  | "Blake3"
  | "Md5"
  | "XxHash64"
  | "XxHash3"
  | "XxHash128";

/** Hidden/system file exclusion filter matching `core::hidden_filter::HiddenFileFilter`. */
export interface HiddenFileFilter {
  exclude_dotfiles: boolean;
  exclude_os_hidden: boolean;
  exclude_system_files: boolean;
}

/** Serialized gitignore-style ignore list matching `core::ignore_list::IgnoreList`. */
export interface IgnoreList {
  patterns: string[];
  case_insensitive: boolean;
}

/** IPC payload configuring inline ignore patterns and optional ignore files (`IgnoreConfigRequest`). */
export interface IgnoreConfigRequest {
  patterns?: string[];
  ignore_files?: string[];
  case_insensitive?: boolean;
}

/** ZIP container compression method (`core::io::compression::ArchiveCompressionMethod`). */
export type ArchiveCompressionMethod = "stored" | "deflate";

/** Named compression presets (`core::io::compression::CompressionPreset`). */
export type CompressionPreset = "none" | "fast" | "balanced" | "best";

/**
 * Validated `.hashed` ZIP compression level (`0..=9`).
 * Rust always serializes `CompressionLevel` as a number (`0..=9`).
 */
export type CompressionLevel = number;

/** Input accepted by Rust when deserializing `CompressionLevel` (`0..=9` or preset name). */
export type CompressionLevelInput = CompressionLevel | CompressionPreset;

/** Compression descriptor stored in `meta.json` (`core::io::compression::CompressionMetadata`). */
export interface CompressionMetadata {
  method: ArchiveCompressionMethod;
  level: CompressionLevel;
}

/** Lightweight ZIP compression summary (`core::io::compression::ArchiveCompressionStats`). */
export interface ArchiveCompressionStats {
  declared?: CompressionMetadata | null;
  tree_zip_method?: ArchiveCompressionMethod | null;
  archive_file_size: number;
  total_compressed_bytes: number;
  total_uncompressed_bytes: number;
  tree_compressed_bytes?: number | null;
  tree_uncompressed_bytes?: number | null;
  encrypted: boolean;
}

/** Supported AEAD encryption cipher (`core::io::encryption::EncryptionCipher`). */
export type EncryptionCipher = "aes-256-gcm";

/** Supported password-based KDF (`core::io::encryption::KeyDerivationAlgorithm`). */
export type KeyDerivationAlgorithm = "argon2id";

/** Inner plaintext compression applied before AEAD encryption (`PayloadCompression`). */
export type PayloadCompression = "none" | "deflate";

/** Named Argon2id cost presets (`app::commands::dto::KdfPreset`). */
export type KdfPreset = "standard" | "interactive" | "high";

/** Argon2id cost parameters (`core::io::encryption::KdfParams`). */
export interface KdfParams {
  memory_kib: number;
  iterations: number;
  parallelism: number;
}

/** Non-secret encryption descriptor stored in `meta.json` (`EncryptionMetadata`). */
export interface EncryptionMetadata {
  cipher: EncryptionCipher;
  kdf: KeyDerivationAlgorithm;
  kdf_params: KdfParams;
  salt: string;
  nonce: string;
  payload_compression: PayloadCompression;
}

/** IPC payload configuring AES-256-GCM + Argon2id encryption (`EncryptionRequest`). */
export interface EncryptionRequest {
  password: string;
  kdf_preset?: KdfPreset;
  kdf_params?: KdfParams;
  payload_compression?: PayloadCompression;
}
