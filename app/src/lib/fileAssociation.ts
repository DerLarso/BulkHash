import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { isBulkHashIpcError } from "./dialogs";

/** Tauri event emitted when `.hashed` files or directories are opened at runtime. */
export const FILES_OPENED_EVENT = "bulkhash:files-opened" as const;

/** Registered snapshot file extension (without leading dot). */
export const SNAPSHOT_FILE_EXTENSION = "hashed" as const;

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
  if (isBulkHashIpcError(err)) {
    return err.message;
  }
  if (err instanceof Error) {
    return err.message;
  }
  return String(err);
}

/** Drains and returns any queued externally opened files/directories in FIFO order. */
export async function takePendingOpenFiles(): Promise<OpenedFileEntry[]> {
  return invoke<OpenedFileEntry[]>("take_pending_open_files");
}

/** Inspects whether `.hashed` is currently registered with BulkHash on the host OS. */
export async function getFileAssociationStatus(): Promise<FileAssociationStatus> {
  return invoke<FileAssociationStatus>("get_file_association_status");
}

/** Registers `.hashed` with BulkHash at user scope (no root/admin required). */
export async function registerFileAssociation(): Promise<FileAssociationActionResult> {
  return invoke<FileAssociationActionResult>("register_file_association");
}

/** Removes BulkHash's user-scope `.hashed` registration from the host OS. */
export async function unregisterFileAssociation(): Promise<FileAssociationActionResult> {
  return invoke<FileAssociationActionResult>("unregister_file_association");
}

/** Subscribes to live `bulkhash:files-opened` events (e.g. double-clicking `.hashed` while open). */
export async function onFilesOpened(
  handler: (event: FilesOpenedEvent) => void,
): Promise<UnlistenFn> {
  return listen<FilesOpenedEvent>(FILES_OPENED_EVENT, (event) => {
    handler(event.payload);
  });
}
