import { type AppSettings, type UpdateSettingsRequest } from "../api";
import type {
  AlgorithmDescriptor,
  CompressionPresetDescriptor,
  HashAlgorithm,
  HashSingleFileRequest,
  HashSingleFileResponse,
  HiddenFileFilter,
  KdfPreset,
  PayloadCompression,
  ScanDirectoryRequest,
  ScanDirectoryResponse,
} from "../types";
import { normalizePathKey } from "../utils/paths";

/** Output persistence mode for a directory scan. */
export type ScanSaveMode = "session_only" | "folder";

/** Named quick presets for hidden & system file filtering. */
export type HiddenFilterPreset = "include_all" | "exclude_hidden" | "exclude_all";

/** Structured client-side validation issue preventing a scan from starting. */
export type ScanValidationCode =
  | "missing_target"
  | "missing_save_folder"
  | "missing_custom_name"
  | "invalid_custom_name"
  | "empty_password"
  | "password_mismatch";

/** Fallback algorithm metadata used in browser preview before Tauri `get_app_info` is available. */
export const FALLBACK_ALGORITHMS: readonly AlgorithmDescriptor[] = [
  {
    id: "Blake3",
    name: "BLAKE3",
    hex_len: 64,
    digest_bytes: 32,
    cryptographic: true,
    is_default: true,
  },
  {
    id: "Sha256",
    name: "SHA-256",
    hex_len: 64,
    digest_bytes: 32,
    cryptographic: true,
    is_default: false,
  },
  {
    id: "Sha512",
    name: "SHA-512",
    hex_len: 128,
    digest_bytes: 64,
    cryptographic: true,
    is_default: false,
  },
  {
    id: "XxHash3",
    name: "xxHash3",
    hex_len: 16,
    digest_bytes: 8,
    cryptographic: false,
    is_default: false,
  },
  {
    id: "XxHash128",
    name: "xxHash128",
    hex_len: 32,
    digest_bytes: 16,
    cryptographic: false,
    is_default: false,
  },
  {
    id: "XxHash64",
    name: "xxHash64",
    hex_len: 16,
    digest_bytes: 8,
    cryptographic: false,
    is_default: false,
  },
  {
    id: "Md5",
    name: "MD5",
    hex_len: 32,
    digest_bytes: 16,
    cryptographic: false,
    is_default: false,
  },
];

/** Fallback compression preset descriptors matching `core::io::compression::CompressionPreset`. */
export const FALLBACK_COMPRESSION_PRESETS: readonly CompressionPresetDescriptor[] = [
  { preset: "none", name: "none", level: 0, is_default: false },
  { preset: "fast", name: "fast", level: 1, is_default: false },
  { preset: "balanced", name: "balanced", level: 6, is_default: true },
  { preset: "best", name: "best", level: 9, is_default: false },
];

/** Clamp a numeric compression level into Rust's valid `0..=9` range. */
export function clampCompressionLevel(level: number): number {
  if (!Number.isFinite(level)) {
    return 6;
  }
  return Math.max(0, Math.min(9, Math.round(level)));
}

/**
 * Reactive in-memory scan configuration store shared across the application so users keep their
 * configured scan parameters while switching views, without ever persisting sensitive encryption
 * passphrases to disk.
 */
export class ScanConfigStore {
  algorithm = $state<HashAlgorithm>("Blake3");
  threadMode = $state<"auto" | "custom">("auto");
  customThreadCount = $state<number>(4);

  excludeDotfiles = $state(false);
  excludeOsHidden = $state(false);
  excludeSystemFiles = $state(false);

  ignorePatterns = $state<string[]>([]);
  ignoreFiles = $state<string[]>([]);
  ignoreCaseInsensitive = $state(false);

  saveMode = $state<ScanSaveMode>("session_only");
  saveFolderPath = $state("");
  useCustomFileName = $state(false);
  customFileName = $state("");
  storeInSession = $state(true);

  compressionLevel = $state<number>(6);
  encryptSnapshot = $state(false);
  encryptionPassword = $state("");
  encryptionPasswordConfirm = $state("");
  kdfPreset = $state<KdfPreset>("standard");
  payloadCompression = $state<PayloadCompression>("deflate");

  expectedHash = $state("");

  isSubmitting = $state(false);
  lastError = $state<string | null>(null);
  lastDirectoryResult = $state<ScanDirectoryResponse | null>(null);
  lastSingleFileResult = $state<HashSingleFileResponse | null>(null);
  /** Per-scan opt-in to run a strictly read-only elevated worker on Linux (`pkexec`) or Windows (UAC + `SeBackupPrivilege`), never persisted. */
  elevatedScan = $state(false);

  #hydrated = false;

  readonly hiddenFilter = $derived<HiddenFileFilter>({
    exclude_dotfiles: this.excludeDotfiles,
    exclude_os_hidden: this.excludeOsHidden,
    exclude_system_files: this.excludeSystemFiles,
  });

  readonly savesToDisk = $derived(this.saveMode !== "session_only");

  readonly activeHiddenCount = $derived(
    Number(this.excludeDotfiles) +
      Number(this.excludeOsHidden) +
      Number(this.excludeSystemFiles),
  );

  readonly activeIgnoreRuleCount = $derived(
    this.ignorePatterns.length + this.ignoreFiles.length,
  );

  /** Hydrates initial configurator values from persisted `AppSettings` once on startup. */
  hydrateFromDefaults(settings: AppSettings | null, defaultThreads?: number): void {
    if (this.#hydrated || !settings) {
      return;
    }
    this.#hydrated = true;
    this.applyDefaults(settings, defaultThreads);
  }

  /** Resets all configurator options back to persisted `AppSettings` defaults. */
  resetToDefaults(settings: AppSettings | null, defaultThreads?: number): void {
    this.#hydrated = Boolean(settings);
    this.applyDefaults(settings, defaultThreads);
    this.lastError = null;
  }

  /** Applies persisted `AppSettings` values into the draft configuration. */
  applyDefaults(settings: AppSettings | null, defaultThreads?: number): void {
    const fallbackThreads = Math.max(1, defaultThreads ?? 4);

    if (!settings) {
      this.algorithm = "Blake3";
      this.threadMode = "auto";
      this.customThreadCount = fallbackThreads;
      this.excludeDotfiles = false;
      this.excludeOsHidden = false;
      this.excludeSystemFiles = false;
      this.ignorePatterns = [];
      this.ignoreFiles = [];
      this.ignoreCaseInsensitive = false;
      this.saveMode = "session_only";
      this.saveFolderPath = "";
      this.useCustomFileName = false;
      this.customFileName = "";
      this.storeInSession = true;
      this.compressionLevel = 6;
      this.encryptSnapshot = false;
      this.elevatedScan = false;
      this.clearPasswords();
      this.kdfPreset = "standard";
      this.payloadCompression = "deflate";
      this.expectedHash = "";
      return;
    }

    this.algorithm = settings.default_algorithm;
    if (settings.default_thread_count && settings.default_thread_count > 0) {
      this.threadMode = "custom";
      this.customThreadCount = settings.default_thread_count;
    } else {
      this.threadMode = "auto";
      this.customThreadCount = fallbackThreads;
    }

    this.excludeDotfiles = settings.default_hidden_filter.exclude_dotfiles;
    this.excludeOsHidden = settings.default_hidden_filter.exclude_os_hidden;
    this.excludeSystemFiles = settings.default_hidden_filter.exclude_system_files;

    this.ignorePatterns = [...settings.default_ignore_patterns];
    this.ignoreFiles = [];
    this.ignoreCaseInsensitive = settings.default_ignore_case_insensitive;

    const savedDir = settings.default_save_directory?.trim() ?? "";
    this.saveFolderPath = savedDir;
    this.useCustomFileName = false;
    this.customFileName = "";
    this.saveMode = savedDir ? "folder" : "session_only";
    this.storeInSession = true;

    this.compressionLevel = clampCompressionLevel(settings.default_compression_level);
    this.encryptSnapshot = false;
    this.clearPasswords();
    this.kdfPreset = "standard";
    this.payloadCompression = "deflate";
    this.expectedHash = "";
  }

  /** Applies one of the quick hidden-file filter presets. */
  applyHiddenPreset(preset: HiddenFilterPreset): void {
    if (preset === "include_all") {
      this.excludeDotfiles = false;
      this.excludeOsHidden = false;
      this.excludeSystemFiles = false;
      return;
    }
    if (preset === "exclude_hidden") {
      this.excludeDotfiles = true;
      this.excludeOsHidden = true;
      this.excludeSystemFiles = false;
      return;
    }
    this.excludeDotfiles = true;
    this.excludeOsHidden = true;
    this.excludeSystemFiles = true;
  }

  /** Parses newline- or comma-separated gitignore patterns and appends unique entries. */
  addIgnorePatterns(rawInput: string): number {
    const candidates = rawInput
      .split(/[\r\n,]+/)
      .map((line) => line.trim())
      .filter((line) => line.length > 0 && !line.startsWith("#"));

    if (candidates.length === 0) {
      return 0;
    }

    const existing = new Set(this.ignorePatterns);
    const additions: string[] = [];
    for (const pattern of candidates) {
      if (!existing.has(pattern)) {
        existing.add(pattern);
        additions.push(pattern);
      }
    }

    if (additions.length > 0) {
      this.ignorePatterns = [...this.ignorePatterns, ...additions];
    }
    return additions.length;
  }

  /** Toggles a single ignore pattern (used by quick preset chips). */
  toggleIgnorePattern(pattern: string): void {
    if (this.ignorePatterns.includes(pattern)) {
      this.ignorePatterns = this.ignorePatterns.filter((item) => item !== pattern);
    } else {
      this.ignorePatterns = [...this.ignorePatterns, pattern];
    }
  }

  /** Removes a single inline ignore pattern. */
  removeIgnorePattern(pattern: string): void {
    this.ignorePatterns = this.ignorePatterns.filter((item) => item !== pattern);
  }

  /** Clears all inline ignore patterns. */
  clearIgnorePatterns(): void {
    this.ignorePatterns = [];
  }

  /** Attaches an external `.gitignore` file path if not already added. */
  addIgnoreFile(path: string): boolean {
    const trimmed = path.trim();
    if (!trimmed) {
      return false;
    }
    const key = normalizePathKey(trimmed);
    if (this.ignoreFiles.some((existing) => normalizePathKey(existing) === key)) {
      return false;
    }
    this.ignoreFiles = [...this.ignoreFiles, trimmed];
    return true;
  }

  /** Removes a previously attached ignore file path. */
  removeIgnoreFile(path: string): void {
    const key = normalizePathKey(path);
    this.ignoreFiles = this.ignoreFiles.filter((item) => normalizePathKey(item) !== key);
  }

  /** Clears sensitive in-memory password fields immediately. */
  clearPasswords(): void {
    this.encryptionPassword = "";
    this.encryptionPasswordConfirm = "";
  }

  /** Validates whether a directory scan can be launched with the current configuration. */
  validateDirectoryScan(targetPath: string | null): ScanValidationCode[] {
    const issues: ScanValidationCode[] = [];
    if (!targetPath || !targetPath.trim()) {
      issues.push("missing_target");
    }

    if (this.saveMode === "folder") {
      if (!this.saveFolderPath.trim()) {
        issues.push("missing_save_folder");
      }
      if (this.useCustomFileName) {
        const trimmedName = this.customFileName.trim();
        const stem = trimmedName.toLowerCase().endsWith(".hashed")
          ? trimmedName.slice(0, -7).trim()
          : trimmedName;
        if (!stem) {
          issues.push("missing_custom_name");
        } else if (
          trimmedName.includes("/") ||
          trimmedName.includes("\\") ||
          trimmedName === "." ||
          trimmedName === ".."
        ) {
          issues.push("invalid_custom_name");
        }
      }
    }

    if (this.savesToDisk && this.encryptSnapshot) {
      if (this.encryptionPassword.length === 0) {
        issues.push("empty_password");
      } else if (this.encryptionPassword !== this.encryptionPasswordConfirm) {
        issues.push("password_mismatch");
      }
    }

    return issues;
  }

  /** Validates whether a single-file hash job can be launched. */
  validateSingleFileScan(targetPath: string | null): ScanValidationCode[] {
    if (!targetPath || !targetPath.trim()) {
      return ["missing_target"];
    }
    return [];
  }

  /**
   * Builds a complete `ScanDirectoryRequest` payload matching the Rust `scan_directory` command.
   *
   * Explicitly sends `thread_count: 0` in auto mode and an explicit `ignore` object so per-scan
   * overrides take precedence over persisted `settings.json` defaults.
   */
  buildDirectoryRequest(targetPath: string): ScanDirectoryRequest {
    const request: ScanDirectoryRequest = {
      path: targetPath,
      algorithm: this.algorithm,
      thread_count: this.threadMode === "custom" ? Math.max(1, Math.round(this.customThreadCount)) : 0,
      hidden_filter: {
        exclude_dotfiles: this.excludeDotfiles,
        exclude_os_hidden: this.excludeOsHidden,
        exclude_system_files: this.excludeSystemFiles,
      },
      ignore: {
        patterns: [...this.ignorePatterns],
        ignore_files: [...this.ignoreFiles],
        case_insensitive: this.ignoreCaseInsensitive,
      },
      store_in_session: this.savesToDisk ? this.storeInSession : true,
      include_tree: false,
      elevated: this.elevatedScan,
    };

    if (this.saveMode === "folder") {
      const folder = this.saveFolderPath.trim();
      if (this.useCustomFileName && this.customFileName.trim()) {
        const trimmedName = this.customFileName.trim();
        const fileName = trimmedName.toLowerCase().endsWith(".hashed")
          ? trimmedName
          : `${trimmedName}.hashed`;
        const sep = folder.includes("\\") && !folder.includes("/") ? "\\" : "/";
        const cleanFolder = folder.replace(/[\\/]+$/, "");
        request.save_to_path = cleanFolder ? `${cleanFolder}${sep}${fileName}` : `${sep}${fileName}`;
      } else {
        request.save_to_folder = folder;
      }
    }

    if (this.savesToDisk) {
      request.compression_level = clampCompressionLevel(this.compressionLevel);
      if (this.encryptSnapshot) {
        request.encryption = {
          password: this.encryptionPassword,
          kdf_preset: this.kdfPreset,
          payload_compression: this.payloadCompression,
        };
      }
    }

    return request;
  }

  /** Builds a `HashSingleFileRequest` payload for the Rust `hash_single_file` command. */
  buildSingleFileRequest(targetPath: string): HashSingleFileRequest {
    const trimmedExpected = this.expectedHash.trim();
    return {
      path: targetPath,
      algorithm: this.algorithm,
      expected_hash: trimmedExpected.length > 0 ? trimmedExpected : null,
    };
  }

  /**
   * Builds a partial `UpdateSettingsRequest` capturing the reusable scan defaults
   * (never includes passwords or per-file save paths).
   */
  buildSettingsPatch(): UpdateSettingsRequest {
    const patch: UpdateSettingsRequest = {
      default_algorithm: this.algorithm,
      default_compression_level: clampCompressionLevel(this.compressionLevel),
      default_thread_count:
        this.threadMode === "custom" ? Math.max(1, Math.round(this.customThreadCount)) : null,
      default_hidden_filter: {
        exclude_dotfiles: this.excludeDotfiles,
        exclude_os_hidden: this.excludeOsHidden,
        exclude_system_files: this.excludeSystemFiles,
      },
      default_ignore_patterns: [...this.ignorePatterns],
      default_ignore_case_insensitive: this.ignoreCaseInsensitive,
    };

    if (this.saveMode === "folder" && this.saveFolderPath.trim()) {
      patch.default_save_directory = this.saveFolderPath.trim();
    }

    return patch;
  }

  /** Returns `true` when the reusable configurator values differ from saved `AppSettings`. */
  differsFromSettings(settings: AppSettings | null): boolean {
    if (!settings) {
      return false;
    }
    if (this.algorithm !== settings.default_algorithm) {
      return true;
    }
    if (clampCompressionLevel(this.compressionLevel) !== settings.default_compression_level) {
      return true;
    }
    const configuredThreads =
      this.threadMode === "custom" ? Math.max(1, Math.round(this.customThreadCount)) : null;
    const savedThreads =
      settings.default_thread_count && settings.default_thread_count > 0
        ? settings.default_thread_count
        : null;
    if (configuredThreads !== savedThreads) {
      return true;
    }
    if (
      this.excludeDotfiles !== settings.default_hidden_filter.exclude_dotfiles ||
      this.excludeOsHidden !== settings.default_hidden_filter.exclude_os_hidden ||
      this.excludeSystemFiles !== settings.default_hidden_filter.exclude_system_files
    ) {
      return true;
    }
    if (this.ignoreCaseInsensitive !== settings.default_ignore_case_insensitive) {
      return true;
    }
    if (this.ignorePatterns.length !== settings.default_ignore_patterns.length) {
      return true;
    }
    for (let i = 0; i < this.ignorePatterns.length; i += 1) {
      if (this.ignorePatterns[i] !== settings.default_ignore_patterns[i]) {
        return true;
      }
    }
    if (this.saveMode === "folder") {
      const currentDir = this.saveFolderPath.trim();
      const savedDir = settings.default_save_directory?.trim() ?? "";
      if (currentDir !== savedDir) {
        return true;
      }
    }
    return false;
  }
}
