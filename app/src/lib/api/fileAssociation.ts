import type { UnlistenFn } from "@tauri-apps/api/event";
import { SNAPSHOT_FILE_EXTENSION, formatIpcError, invokeIpc, listenIpc } from "./client";

/** Tauri event emitted when `.hashed` files or directories are opened at runtime. */
export const FILES_OPENED_EVENT = "bulkhash:files-opened" as const;

export { SNAPSHOT_FILE_EXTENSION };

/** Registered MIME type for `.hashed` snapshot archives. */
export const SNAPSHOT_MIME_TYPE = "application/x-bulkhash-snapshot" as const;

/** Classification of an externally opened path. */
export type OpenedPathKind = "snapshot" | "directory" | "file";

/** Origin of an external file-open request. */
export type FileOpenSource = "startup_args" | "single_instance" | "os_open_event";

/** Structured entry representing a file or directory passed to BulkHash by the OS. */
export interface OpenedFileEntry {
  path: string;
  kind: OpenedPathKind;
  is_snapshot: boolean;
  exists: boolean;
  source: FileOpenSource;
}

/** Lightweight filesystem classification returned by `classifyPaths` (e.g. for Drag & Drop). */
export interface ClassifiedPathEntry {
  path: string;
  kind: OpenedPathKind;
  is_snapshot: boolean;
  exists: boolean;
}

/** Payload emitted on `bulkhash:files-opened` when new paths arrive while BulkHash is running. */
export interface FilesOpenedEvent {
  source: FileOpenSource;
  entries: OpenedFileEntry[];
  paths: string[];
}

/** Scope at which OS `.hashed` file association is managed on the current platform. */
export type FileAssociationRegistrationScope = "user" | "bundle_managed" | "unsupported";

/** Current OS `.hashed` file association status returned by `getFileAssociationStatus`. */
export interface FileAssociationStatus {
  extension: string;
  mime_type: string;
  registered: boolean;
  can_manage: boolean;
  scope: FileAssociationRegistrationScope;
  executable_path?: string | null;
  desktop_entry_path?: string | null;
  mime_package_path?: string | null;
  detail: string;
}

/** Result returned by `registerFileAssociation` and `unregisterFileAssociation`. */
export interface FileAssociationActionResult {
  changed: boolean;
  status: FileAssociationStatus;
  message: string;
}

/** Formats an IPC or runtime file-association error into a clean user-facing message. */
export function formatFileAssociationError(err: unknown): string {
  return formatIpcError(err);
}

/** Drains and returns any queued externally opened files/directories in FIFO order. */
export async function takePendingOpenFiles(): Promise<OpenedFileEntry[]> {
  return invokeIpc<OpenedFileEntry[]>("take_pending_open_files");
}

/** Inspects whether `.hashed` is currently registered with BulkHash on the host OS. */
export async function getFileAssociationStatus(): Promise<FileAssociationStatus> {
  return invokeIpc<FileAssociationStatus>("get_file_association_status");
}

/** Classifies raw filesystem paths into snapshots (`.hashed`), directories, or regular files. */
export async function classifyPaths(paths: string[]): Promise<ClassifiedPathEntry[]> {
  if (paths.length === 0) {
    return [];
  }
  return invokeIpc<ClassifiedPathEntry[]>("classify_paths", { paths });
}

/** Subscribes to live `bulkhash:files-opened` events (e.g. double-clicking `.hashed` while open). */
export async function onFilesOpened(
  handler: (event: FilesOpenedEvent) => void,
): Promise<UnlistenFn> {
  return listenIpc<FilesOpenedEvent>(FILES_OPENED_EVENT, handler);
}
