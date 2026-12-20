import type {
  ArchiveCompressionStats,
  CompressionLevel,
  CompressionLevelInput,
  CompressionMetadata,
  EncryptionMetadata,
  EncryptionRequest,
  HashAlgorithm,
  HiddenFileFilter,
  IgnoreList,
  IsoDateTimeUtc,
  RustDuration,
} from "./common";

/** Extended filesystem metadata for an individual file (`core::structs::file_metadata::FileMetadata`). */
export interface FileMetadata {
  size?: number | null;
  modified_utc?: IsoDateTimeUtc | null;
}

/** Successfully hashed file entry inside a `DirectoryNode` (`FileEntry` serialized with `hash`). */
export interface HashedFileEntry extends FileMetadata {
  hash: string;
  error?: never;
}

/** Errored file entry inside a `DirectoryNode` (`FileEntry` serialized with `error`). */
export interface ErroredFileEntry extends FileMetadata {
  error: string;
  hash?: never;
}

/** Per-file entry stored inside `DirectoryNode::files` (`core::io::directory_node::FileEntry`). */
export type FileEntry = HashedFileEntry | ErroredFileEntry;

/** Type guard checking whether a `FileEntry` holds a valid hash digest. */
export function isHashedFileEntry(entry: FileEntry): entry is HashedFileEntry {
  return "hash" in entry && typeof entry.hash === "string";
}

/** Type guard checking whether a `FileEntry` holds a scan/hashing error. */
export function isErroredFileEntry(entry: FileEntry): entry is ErroredFileEntry {
  return "error" in entry && typeof entry.error === "string";
}

/** Single-pass structural and byte-size summary counts for a `DirectoryNode` subtree. */
export interface DirectoryTreeCounts {
  file_count: number;
  hashed_file_count: number;
  error_count: number;
  total_size: number;
  hashed_size: number;
}

/** Recursive directory snapshot tree (`core::io::directory_node::DirectoryNode`). */
export interface DirectoryNode {
  name: string;
  files: Record<string, FileEntry>;
  sub_directories: Record<string, DirectoryNode>;
}

/** Snapshot metadata stored in `meta.json` (`core::io::meta_data::MetaData`). */
export interface MetaData {
  version: number;
  files_hashed: number;
  hash_time: RustDuration;
  date_utc: IsoDateTimeUtc;
  local_time: string;
  os: string;
  algorithm?: HashAlgorithm | null;
  ignore_list?: IgnoreList | null;
  hidden_filter?: HiddenFileFilter | null;
  total_size?: number | null;
  migrated_from?: number | null;
  encryption?: EncryptionMetadata | null;
  compression?: CompressionMetadata | null;
}

/** Format compatibility status of a `.hashed` archive (`core::io::migration::VersionCompatibility`). */
export type VersionCompatibility =
  | { status: "Current" }
  | {
      status: "NeedsMigration";
      from_version: number;
      to_version: number;
      steps_required: number;
    }
  | {
      status: "Unsupported";
      found_version: number;
      min_supported: number;
      max_supported: number;
    };

/** Lightweight archive probe returned without decrypting/loading `tree.json` (`ArchiveVersionInfo`). */
export interface ArchiveVersionInfo {
  version: number;
  current_version: number;
  compatibility: VersionCompatibility;
  encrypted: boolean;
  encryption?: EncryptionMetadata | null;
  compression?: CompressionMetadata | null;
  entries: string[];
}

/** Single migration hop executed when upgrading an older snapshot (`MigrationStepRecord`). */
export interface MigrationStepRecord {
  from_version: number;
  to_version: number;
  description: string;
  notes?: string[];
}

/** Summary of format version migration performed on load or upgrade (`MigrationReport`). */
export interface MigrationReport {
  original_version: number;
  target_version: number;
  steps?: MigrationStepRecord[];
  backup_path?: string | null;
}

/** Lightweight metadata probe (`core::io::file_manager::ArchiveMetadataInfo`). */
export interface ArchiveMetadataInfo {
  meta: MetaData;
  archive_hash: string;
  version: number;
  encrypted: boolean;
  needs_migration: boolean;
}

/** Full in-memory representation of a `.hashed` archive (`BulkHashFileStruct`). */
export interface BulkHashFileStruct {
  meta: MetaData;
  tree: DirectoryNode;
  hash: string;
  migration?: MigrationReport | null;
}

/** Single-file hash result (`core::structs::single_file_hash::SingleFileHash`). */
export interface SingleFileHash {
  path: string;
  file_name: string;
  hash: string;
  algorithm: HashAlgorithm;
  file_size: number;
  modified_utc?: IsoDateTimeUtc | null;
  hash_time: RustDuration;
}

/** Summary of a `.hashed` snapshot currently loaded in Rust's `AppState`. */
export interface LoadedSnapshotSummary {
  snapshot_id: number;
  source_path?: string | null;
  opened_at_utc: IsoDateTimeUtc;
  files_hashed: number;
  total_size?: number | null;
  algorithm?: HashAlgorithm | null;
  encrypted: boolean;
  compression_level?: CompressionLevel | null;
  version: number;
  was_migrated: boolean;
  tree_hash: string;
}

/** Snapshot input reference for diff/duplicate/integrity commands (`SnapshotInput`). */
export type SnapshotInput =
  | { kind: "loaded"; snapshot_id: number }
  | { kind: "file"; path: string; password?: string | null };

// ---------------------------------------------------------------------------
// Snapshot IPC Request / Response DTOs
// ---------------------------------------------------------------------------

/** Passwordless inspection report returned by `inspect_snapshot`. */
export interface SnapshotInspectionResponse {
  path: string;
  version_info: ArchiveVersionInfo;
  compression_stats: ArchiveCompressionStats;
  space_savings_percent: number;
  metadata?: ArchiveMetadataInfo | null;
}

/** Request payload for `load_snapshot`. */
export interface LoadSnapshotRequest {
  path: string;
  password?: string | null;
  include_tree?: boolean;
}

/** Response payload returned by `load_snapshot`. */
export interface LoadSnapshotResponse {
  snapshot_id: number;
  summary: LoadedSnapshotSummary;
  meta: MetaData;
  root_name: string;
  file_count: number;
  hashed_file_count: number;
  error_count: number;
  total_size: number;
  migration?: MigrationReport | null;
  tree?: DirectoryNode | null;
}

/** Metadata and structural counts returned by `get_snapshot_details`. */
export interface SnapshotDetailsResponse {
  snapshot_id: number;
  summary: LoadedSnapshotSummary;
  meta: MetaData;
  root_name: string;
  file_count: number;
  hashed_file_count: number;
  error_count: number;
  total_size: number;
  migration?: MigrationReport | null;
}

/** Request payload for `save_snapshot`. */
export interface SaveSnapshotRequest {
  snapshot_id: number;
  folder_path?: string | null;
  destination_path?: string | null;
  compression_level?: CompressionLevelInput | null;
  encryption?: EncryptionRequest | null;
  update_source_path?: boolean;
}

/** Response payload returned by `save_snapshot`. */
export interface SaveSnapshotResponse {
  snapshot_id: number;
  saved_path: string;
  encrypted: boolean;
  compression_level: CompressionLevel;
  archive_file_size?: number | null;
  summary: LoadedSnapshotSummary;
}

/** Request payload for `get_snapshot_directory`. */
export interface SnapshotDirectoryRequest {
  snapshot_id: number;
  relative_path?: string;
  offset?: number;
  limit?: number | null;
}

/** Single file row inside a loaded snapshot directory view or search result. */
export interface SnapshotFileRow {
  name: string;
  relative_path: string;
  parent_path: string;
  entry: FileEntry;
}

/** Lightweight subdirectory summary row inside `SnapshotDirectoryView`. */
export interface SnapshotSubdirectoryRow {
  name: string;
  relative_path: string;
  direct_file_count: number;
  direct_subdir_count: number;
  total_file_count: number;
  error_count: number;
  total_size: number;
}

/** Single-level directory view returned by `get_snapshot_directory`. */
export interface SnapshotDirectoryView {
  snapshot_id: number;
  name: string;
  relative_path: string;
  files: SnapshotFileRow[];
  sub_directories: SnapshotSubdirectoryRow[];
  total_files?: number;
  total_sub_directories?: number;
  has_more_files?: boolean;
  has_more_sub_directories?: boolean;
}

/** Request payload for `get_snapshot_file`. */
export interface SnapshotFileRequest {
  snapshot_id: number;
  relative_path: string;
}

/** Request payload for `search_snapshot_files`. */
export interface SearchSnapshotFilesRequest {
  snapshot_id: number;
  query?: string | null;
  extension?: string | null;
  errors_only?: boolean;
  offset?: number;
  limit?: number | null;
}

/** Paginated response returned by `search_snapshot_files`. */
export interface SearchSnapshotFilesResponse {
  snapshot_id: number;
  total_matched: number;
  offset: number;
  limit?: number | null;
  has_more: boolean;
  items: SnapshotFileRow[];
}

/** Request payload for `encrypt_snapshot_file`. */
export interface EncryptSnapshotFileRequest {
  source_path: string;
  destination_path: string;
  encryption: EncryptionRequest;
}

/** Request payload for `decrypt_snapshot_file`. */
export interface DecryptSnapshotFileRequest {
  source_path: string;
  destination_path: string;
  password: string;
}

/** Request payload for `reencrypt_snapshot_file`. */
export interface ReencryptSnapshotFileRequest {
  source_path: string;
  destination_path: string;
  current_password: string;
  new_encryption: EncryptionRequest;
}

/** Request payload for `recompress_snapshot_file`. */
export interface RecompressSnapshotFileRequest {
  source_path: string;
  destination_path: string;
  compression_level: CompressionLevelInput;
  password?: string | null;
}

/** Request payload for `migrate_snapshot_file`. */
export interface MigrateSnapshotFileRequest {
  source_path: string;
  destination_path?: string | null;
  in_place?: boolean;
  create_backup?: boolean;
  password?: string | null;
}
