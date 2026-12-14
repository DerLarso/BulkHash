import {
  SNAPSHOT_FILE_EXTENSION,
  formatIpcError,
  invokeIpc,
  isBulkHashIpcError,
  type BulkHashIpcError,
} from "./client";

export { SNAPSHOT_FILE_EXTENSION, isBulkHashIpcError, type BulkHashIpcError };

/** Human-readable filter label matching the Rust dialog backend. */
export const SNAPSHOT_DIALOG_FILTER_NAME = "BulkHash Snapshot (*.hashed)" as const;

/** Single extension filter entry for `pickFile` / `pickFileDialog`. */
export interface DialogFileFilter {
  /** Human-readable label shown in the OS file type selector. */
  name: string;
  /** File extensions without leading dots or wildcards (e.g. `["txt", "ignore"]`). */
  extensions: string[];
}

/** Supported report/changelog export formats for `pickSaveExportFile`. */
export type ExportDialogFormat = "markdown" | "html" | "csv" | "json";

/** Request options for `pickFolder` / `pickFolderDialog` (strict single-folder picker). */
export interface PickFolderRequest {
  title?: string;
  default_directory?: string;
  can_create_directories?: boolean;
}

/** Request options for `pickSnapshotFile` and `pickSnapshotFiles` (strictly `.hashed` only). */
export interface PickSnapshotFileRequest {
  title?: string;
  default_directory?: string;
}

/** Request options for `pickSaveSnapshotFile` (strictly `.hashed` destination). */
export interface SaveSnapshotDialogRequest {
  title?: string;
  default_directory?: string;
  default_file_name?: string;
  can_create_directories?: boolean;
}

/** Request options for `pickFile` / `pickFileDialog` (strict single-file picker). */
export interface PickFileRequest {
  title?: string;
  default_directory?: string;
  filters?: DialogFileFilter[];
}

/** Request options for `pickSaveExportFile`. */
export interface SaveExportDialogRequest {
  format: ExportDialogFormat;
  title?: string;
  default_directory?: string;
  default_file_name?: string;
  can_create_directories?: boolean;
}

/** Result returned by single-path open dialogs (`pick_folder`, `pick_snapshot_file`, `pick_file`). */
export interface DialogPathResponse {
  path?: string;
  cancelled: boolean;
}

/** Result returned by multi-path open dialogs (`pick_snapshot_files`). */
export interface DialogPathsResponse {
  paths: string[];
  cancelled: boolean;
}

/** Result returned by save dialogs (`pick_save_snapshot_file`, `pick_save_export_file`). */
export interface DialogSavePathResponse {
  path?: string;
  cancelled: boolean;
  extension_appended: boolean;
  already_exists: boolean;
}

/** Request payload for `reveal_in_file_manager`. */
export interface RevealInFileManagerRequest {
  /** Absolute filesystem path (or root base path when `relative_path` is provided). */
  path: string;
  /** Optional `/`-separated relative path inside `path`. */
  relative_path?: string | null;
}

/** Response payload returned by `reveal_in_file_manager`. */
export interface RevealInFileManagerResponse {
  /** Concrete filesystem path opened or highlighted in the OS file manager. */
  revealed_path: string;
  /** `true` when the target no longer existed and the nearest existing parent folder was opened. */
  fallback_to_parent: boolean;
}

/** Formats an IPC or runtime error into a clean user-facing message. */
export function formatDialogError(err: unknown): string {
  return formatIpcError(err);
}

/** Checks case-insensitively whether a file path carries the `.hashed` extension. */
export function hasSnapshotExtension(path: string): boolean {
  const normalized = path.trim();
  const lastSlash = Math.max(normalized.lastIndexOf("/"), normalized.lastIndexOf("\\"));
  const fileName = lastSlash >= 0 ? normalized.slice(lastSlash + 1) : normalized;
  const dotIndex = fileName.lastIndexOf(".");
  if (dotIndex <= 0) {
    return false;
  }
  return fileName.slice(dotIndex + 1).toLowerCase() === SNAPSHOT_FILE_EXTENSION;
}

function cleanOptionalString(value?: string): string | undefined {
  if (value === undefined) {
    return undefined;
  }
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
}

function buildFolderPayload(options?: PickFolderRequest): PickFolderRequest | undefined {
  if (!options) {
    return undefined;
  }
  const payload: PickFolderRequest = {};
  const title = cleanOptionalString(options.title);
  const defaultDir = cleanOptionalString(options.default_directory);
  if (title !== undefined) {
    payload.title = title;
  }
  if (defaultDir !== undefined) {
    payload.default_directory = defaultDir;
  }
  if (options.can_create_directories !== undefined) {
    payload.can_create_directories = options.can_create_directories;
  }
  return payload;
}

function buildSnapshotOpenPayload(
  options?: PickSnapshotFileRequest,
): PickSnapshotFileRequest | undefined {
  if (!options) {
    return undefined;
  }
  const payload: PickSnapshotFileRequest = {};
  const title = cleanOptionalString(options.title);
  const defaultDir = cleanOptionalString(options.default_directory);
  if (title !== undefined) {
    payload.title = title;
  }
  if (defaultDir !== undefined) {
    payload.default_directory = defaultDir;
  }
  return payload;
}

function buildSaveSnapshotPayload(
  options?: SaveSnapshotDialogRequest,
): SaveSnapshotDialogRequest | undefined {
  if (!options) {
    return undefined;
  }
  const payload: SaveSnapshotDialogRequest = {};
  const title = cleanOptionalString(options.title);
  const defaultDir = cleanOptionalString(options.default_directory);
  const defaultFileName = cleanOptionalString(options.default_file_name);
  if (title !== undefined) {
    payload.title = title;
  }
  if (defaultDir !== undefined) {
    payload.default_directory = defaultDir;
  }
  if (defaultFileName !== undefined) {
    payload.default_file_name = defaultFileName;
  }
  if (options.can_create_directories !== undefined) {
    payload.can_create_directories = options.can_create_directories;
  }
  return payload;
}

function buildPickFilePayload(options?: PickFileRequest): PickFileRequest | undefined {
  if (!options) {
    return undefined;
  }
  const payload: PickFileRequest = {};
  const title = cleanOptionalString(options.title);
  const defaultDir = cleanOptionalString(options.default_directory);
  if (title !== undefined) {
    payload.title = title;
  }
  if (defaultDir !== undefined) {
    payload.default_directory = defaultDir;
  }
  if (options.filters && options.filters.length > 0) {
    payload.filters = options.filters.map((filter) => ({
      name: filter.name.trim(),
      extensions: filter.extensions.map((ext) => ext.trim()),
    }));
  }
  return payload;
}

/**
 * Opens the native OS folder picker in strict single-directory mode.
 *
 * Files cannot be selected in the OS dialog and the Rust backend re-verifies that the returned
 * path exists and is a real directory.
 */
export async function pickFolderDialog(
  options?: PickFolderRequest,
): Promise<DialogPathResponse> {
  const request = buildFolderPayload(options);
  return invokeIpc<DialogPathResponse>("pick_folder", request ? { request } : {});
}

/**
 * Opens the native OS folder picker and returns the selected directory path, or `null` if the
 * user cancelled.
 */
export async function pickFolder(options?: PickFolderRequest): Promise<string | null> {
  const response = await pickFolderDialog(options);
  return response.cancelled ? null : (response.path ?? null);
}

/**
 * Opens the native OS file picker strictly restricted to a single `.hashed` snapshot archive.
 *
 * Folders and non-`.hashed` files are filtered out in the OS dialog and rejected by the Rust
 * backend if manually entered.
 */
export async function pickSnapshotFileDialog(
  options?: PickSnapshotFileRequest,
): Promise<DialogPathResponse> {
  const request = buildSnapshotOpenPayload(options);
  return invokeIpc<DialogPathResponse>("pick_snapshot_file", request ? { request } : {});
}

/**
 * Opens the native OS single-`.hashed` file picker and returns the validated `.hashed` path, or
 * `null` if cancelled.
 */
export async function pickSnapshotFile(
  options?: PickSnapshotFileRequest,
): Promise<string | null> {
  const response = await pickSnapshotFileDialog(options);
  return response.cancelled ? null : (response.path ?? null);
}

/**
 * Opens the native OS multi-file picker strictly restricted to `.hashed` snapshot archives.
 */
export async function pickSnapshotFilesDialog(
  options?: PickSnapshotFileRequest,
): Promise<DialogPathsResponse> {
  const request = buildSnapshotOpenPayload(options);
  return invokeIpc<DialogPathsResponse>("pick_snapshot_files", request ? { request } : {});
}

/**
 * Opens the native OS multi-`.hashed` file picker and returns validated, deduplicated paths
 * (empty array when cancelled).
 */
export async function pickSnapshotFiles(
  options?: PickSnapshotFileRequest,
): Promise<string[]> {
  const response = await pickSnapshotFilesDialog(options);
  return response.cancelled ? [] : response.paths;
}

/**
 * Opens the native OS Save File dialog strictly locked to `.hashed` snapshot archives.
 *
 * Automatically appends `.hashed` if the user omits an extension and rejects explicit
 * non-`.hashed` extensions or directories.
 */
export async function pickSaveSnapshotFile(
  options?: SaveSnapshotDialogRequest,
): Promise<DialogSavePathResponse> {
  const request = buildSaveSnapshotPayload(options);
  return invokeIpc<DialogSavePathResponse>("pick_save_snapshot_file", request ? { request } : {});
}

/**
 * Opens the native OS single-file picker (rejects folders; enforces optional extension filters).
 */
export async function pickFileDialog(options?: PickFileRequest): Promise<DialogPathResponse> {
  const request = buildPickFilePayload(options);
  return invokeIpc<DialogPathResponse>("pick_file", request ? { request } : {});
}

/**
 * Opens the native OS single-file picker and returns the selected regular file path, or `null`
 * if cancelled.
 */
export async function pickFile(options?: PickFileRequest): Promise<string | null> {
  const response = await pickFileDialog(options);
  return response.cancelled ? null : (response.path ?? null);
}

/**
 * Opens the native OS Save File dialog strictly locked to a supported export format
 * (`markdown`, `html`, `csv`, or `json`).
 */
export async function pickSaveExportFile(
  options: SaveExportDialogRequest,
): Promise<DialogSavePathResponse> {
  const request: SaveExportDialogRequest = {
    format: options.format,
  };
  const title = cleanOptionalString(options.title);
  const defaultDir = cleanOptionalString(options.default_directory);
  const defaultFileName = cleanOptionalString(options.default_file_name);
  if (title !== undefined) {
    request.title = title;
  }
  if (defaultDir !== undefined) {
    request.default_directory = defaultDir;
  }
  if (defaultFileName !== undefined) {
    request.default_file_name = defaultFileName;
  }
  if (options.can_create_directories !== undefined) {
    request.can_create_directories = options.can_create_directories;
  }
  return invokeIpc<DialogSavePathResponse>("pick_save_export_file", { request });
}

// ---------------------------------------------------------------------------
// Domain-specific BulkHash dialog presets
// ---------------------------------------------------------------------------

/** Opens a strict single-folder picker for selecting a directory to scan. */
export function pickScanFolder(defaultDirectory?: string): Promise<string | null> {
  return pickFolder({
    title: "Ordner zum Scannen auswählen",
    default_directory: defaultDirectory,
    can_create_directories: false,
  });
}

/** Opens a strict single-folder picker for live folder comparison / integrity checks. */
export function pickLiveCompareFolder(defaultDirectory?: string): Promise<string | null> {
  return pickFolder({
    title: "Zielordner für Live-Vergleich auswählen",
    default_directory: defaultDirectory,
    can_create_directories: false,
  });
}

/** Opens a strict single-folder picker for choosing where auto-named `.hashed` files are saved. */
export function pickSnapshotOutputFolder(defaultDirectory?: string): Promise<string | null> {
  return pickFolder({
    title: "Zielordner für Snapshot (.hashed) auswählen",
    default_directory: defaultDirectory,
    can_create_directories: true,
  });
}

/** Opens a strict single-file picker for hashing an individual file (`hash_single_file`). */
export function pickSingleHashFile(defaultDirectory?: string): Promise<string | null> {
  return pickFile({
    title: "Einzeldatei zum Hashen auswählen",
    default_directory: defaultDirectory,
  });
}

/** Opens a strict single-file picker for loading a `.gitignore` file. */
export function pickIgnoreFile(defaultDirectory?: string): Promise<string | null> {
  return pickFile({
    title: "Ignore-Datei auswählen",
    default_directory: defaultDirectory,
  });
}

/**
 * Reveals a saved file or directory directly in the operating system's native file manager
 * (Windows Explorer, macOS Finder, or Linux file manager).
 */
export async function revealInFileManager(
  request: RevealInFileManagerRequest,
): Promise<RevealInFileManagerResponse> {
  const payload: RevealInFileManagerRequest = {
    path: request.path.trim(),
  };
  const rel = cleanOptionalString(request.relative_path ?? undefined);
  if (rel !== undefined) {
    payload.relative_path = rel;
  }
  return invokeIpc<RevealInFileManagerResponse>("reveal_in_file_manager", { request: payload });
}
