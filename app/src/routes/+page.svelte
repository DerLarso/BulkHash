<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import {
    formatDialogError,
    pickSaveSnapshotFile,
    pickScanFolder,
    pickSingleHashFile,
    pickSnapshotFile,
    pickSnapshotFiles,
  } from "../lib/dialogs";

  interface AppDirectories {
    config_dir: string | null;
    data_dir: string | null;
    cache_dir: string | null;
    log_dir: string | null;
  }

  interface AppInfo {
    identity: {
      name: string;
      version: string;
      identifier: string;
      description: string;
    };
    platform: {
      os: string;
      arch: string;
      wayland_detected: boolean;
      available_parallelism: number;
      default_rayon_threads: number;
    };
    capabilities: {
      file_extension: string;
      current_version: number;
      min_supported_version: number;
      supports_encryption: boolean;
      default_algorithm: string;
      supported_algorithms: Array<{
        id: string;
        name: string;
        hex_length: number;
        cryptographic: boolean;
        is_default: boolean;
      }>;
      compression_presets: Array<{
        id: string;
        level: number;
        is_default: boolean;
      }>;
    };
    directories: AppDirectories;
    initialized: boolean;
  }

  interface AppStatus {
    initialized: boolean;
    shutting_down: boolean;
    uptime_ms: number;
    active_scan_count: number;
    paused_scan_count: number;
    loaded_snapshot_count: number;
    loaded_diff_count: number;
    pending_startup_paths_count: number;
  }

  function formatIpcError(err: unknown): string {
    if (
      typeof err === "object" &&
      err !== null &&
      "message" in err &&
      typeof (err as { message?: unknown }).message === "string"
    ) {
      return (err as { message: string }).message;
    }
    if (err instanceof Error) {
      return err.message;
    }
    return String(err);
  }

  let appInfo = $state<AppInfo | null>(null);
  let appStatus = $state<AppStatus | null>(null);
  let startupPaths = $state<string[]>([]);
  let pingResult = $state<string | null>(null);
  let errorMsg = $state<string | null>(null);

  let dialogBusy = $state(false);
  let dialogLabel = $state<string | null>(null);
  let dialogPaths = $state<string[]>([]);
  let dialogNote = $state<string | null>(null);
  let dialogError = $state<string | null>(null);

  async function runDialogAction(label: string, action: () => Promise<void>) {
    if (dialogBusy) {
      return;
    }
    dialogBusy = true;
    dialogLabel = label;
    dialogPaths = [];
    dialogNote = null;
    dialogError = null;
    try {
      await action();
    } catch (err) {
      dialogError = formatDialogError(err);
    } finally {
      dialogBusy = false;
    }
  }

  function handlePickFolder() {
    void runDialogAction("Ordner (nur ein Ordner)", async () => {
      const selected = await pickScanFolder();
      if (selected) {
        dialogPaths = [selected];
      } else {
        dialogNote = "Auswahl abgebrochen";
      }
    });
  }

  function handlePickSnapshot() {
    void runDialogAction("Snapshot öffnen (nur .hashed)", async () => {
      const selected = await pickSnapshotFile({
        title: "BulkHash-Snapshot (.hashed) öffnen",
      });
      if (selected) {
        dialogPaths = [selected];
      } else {
        dialogNote = "Auswahl abgebrochen";
      }
    });
  }

  function handlePickSnapshots() {
    void runDialogAction("Mehrere Snapshots (nur .hashed)", async () => {
      const selected = await pickSnapshotFiles({
        title: "BulkHash-Snapshots (.hashed) öffnen",
      });
      if (selected.length > 0) {
        dialogPaths = selected;
      } else {
        dialogNote = "Auswahl abgebrochen";
      }
    });
  }

  function handleSaveSnapshot() {
    void runDialogAction("Snapshot speichern (nur .hashed)", async () => {
      const result = await pickSaveSnapshotFile({
        title: "BulkHash-Snapshot (.hashed) speichern",
        default_file_name: "snapshot.hashed",
      });
      if (result.cancelled || !result.path) {
        dialogNote = "Speichern abgebrochen";
        return;
      }
      dialogPaths = [result.path];
      const hints: string[] = [];
      if (result.extension_appended) {
        hints.push(".hashed automatisch ergänzt");
      }
      if (result.already_exists) {
        hints.push("Datei existiert bereits");
      }
      if (hints.length > 0) {
        dialogNote = hints.join(" · ");
      }
    });
  }

  function handlePickSingleFile() {
    void runDialogAction("Einzeldatei (keine Ordner)", async () => {
      const selected = await pickSingleHashFile();
      if (selected) {
        dialogPaths = [selected];
      } else {
        dialogNote = "Auswahl abgebrochen";
      }
    });
  }

  async function refreshBackendState() {
    errorMsg = null;
    try {
      const [pong, info, status, initialPaths] = await Promise.all([
        invoke<string>("ping"),
        invoke<AppInfo>("get_app_info"),
        invoke<AppStatus>("get_app_status"),
        invoke<string[]>("take_startup_paths"),
      ]);
      pingResult = pong;
      appInfo = info;
      appStatus = status;
      if (initialPaths.length > 0) {
        startupPaths = [...startupPaths, ...initialPaths];
      }
    } catch (err) {
      errorMsg = formatIpcError(err);
    }
  }

  onMount(() => {
    void refreshBackendState();
  });
</script>

<main class="shell">
  <header class="header">
    <h1>{appInfo?.identity.name ?? "BulkHash"}</h1>
    <p class="subtitle">
      {#if appInfo}
        v{appInfo.identity.version} · {appInfo.platform.os} ({appInfo.platform.arch})
      {:else}
        Desktop Runtime
      {/if}
    </p>
  </header>

  {#if errorMsg}
    <section class="card error">
      <h2>IPC Verbindung fehlgeschlagen</h2>
      <p>{errorMsg}</p>
      <button type="button" onclick={refreshBackendState}>Erneut prüfen</button>
    </section>
  {:else if appInfo && appStatus}
    <section class="card">
      <div class="row">
        <span>Backend-Status</span>
        <strong>{appStatus.initialized && pingResult === "pong" ? "Bereit" : "Initialisiert..."}</strong>
      </div>
      <div class="row">
        <span>Format</span>
        <strong>
          .{appInfo.capabilities.file_extension} v{appInfo.capabilities.current_version}
          (ab v{appInfo.capabilities.min_supported_version})
        </strong>
      </div>
      <div class="row">
        <span>Threads</span>
        <strong>{appInfo.platform.default_rayon_threads} / {appInfo.platform.available_parallelism}</strong>
      </div>
      <div class="row">
        <span>Algorithmen</span>
        <strong>{appInfo.capabilities.supported_algorithms.map((a) => a.name).join(", ")}</strong>
      </div>
      <div class="row">
        <span>Aktive Scans / Geladene Snapshots</span>
        <strong>{appStatus.active_scan_count} / {appStatus.loaded_snapshot_count}</strong>
      </div>
    </section>

    <section class="card dialog-card">
      <div class="card-head">
        <h2>Native Dateidialoge</h2>
        <span class="hint">System-Explorer mit strikter Ordner- &amp; .hashed-Filterung</span>
      </div>

      <div class="actions">
        <button type="button" disabled={dialogBusy} onclick={handlePickFolder}>
          Ordner auswählen
        </button>
        <button type="button" disabled={dialogBusy} onclick={handlePickSnapshot}>
          .hashed öffnen
        </button>
        <button type="button" disabled={dialogBusy} onclick={handlePickSnapshots}>
          Mehrere .hashed
        </button>
        <button type="button" disabled={dialogBusy} onclick={handleSaveSnapshot}>
          .hashed speichern
        </button>
        <button type="button" disabled={dialogBusy} onclick={handlePickSingleFile}>
          Einzeldatei
        </button>
      </div>

      {#if dialogError}
        <p class="dialog-error">{dialogError}</p>
      {:else if dialogLabel}
        <div class="dialog-result">
          <span class="result-label">{dialogLabel}</span>
          {#if dialogPaths.length > 0}
            <ul class="path-list">
              {#each dialogPaths as selectedPath}
                <li><code>{selectedPath}</code></li>
              {/each}
            </ul>
          {/if}
          {#if dialogNote}
            <span class="hint">{dialogNote}</span>
          {/if}
        </div>
      {/if}
    </section>
  {:else}
    <section class="card">
      <p>Verbinde mit Tauri-Backend…</p>
    </section>
  {/if}
</main>

<style>
  :global(:root) {
    font-family: Inter, system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
    color: #0f172a;
    background-color: #f8fafc;
  }

  .shell {
    max-width: 720px;
    margin: 0 auto;
    padding: 3rem 1.5rem;
  }

  .header {
    margin-bottom: 1.5rem;
  }

  h1 {
    margin: 0;
    font-size: 2rem;
  }

  .subtitle {
    margin: 0.25rem 0 0;
    color: #475569;
  }

  .card {
    background: #ffffff;
    border: 1px solid #e2e8f0;
    border-radius: 12px;
    padding: 1.25rem 1.5rem;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
  }

  .card.error {
    border-color: #f87171;
  }

  .dialog-card {
    margin-top: 1rem;
  }

  .card-head {
    display: flex;
    flex-direction: column;
    gap: 0.2rem;
  }

  .card-head h2 {
    margin: 0;
    font-size: 1.05rem;
  }

  .hint,
  .result-label {
    font-size: 0.875rem;
    color: #475569;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .dialog-result {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding-top: 0.5rem;
    border-top: 1px solid #e2e8f0;
  }

  .path-list {
    margin: 0;
    padding-left: 1.25rem;
    display: flex;
    flex-direction: column;
    gap: 0.25rem;
  }

  .path-list code {
    font-size: 0.85rem;
    word-break: break-all;
  }

  .dialog-error {
    margin: 0;
    color: #dc2626;
    font-size: 0.9rem;
  }

  .row {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
    flex-wrap: wrap;
  }

  .row span {
    color: #475569;
  }

  button {
    align-self: flex-start;
    padding: 0.5rem 1rem;
    border-radius: 8px;
    border: 1px solid #cbd5e1;
    background: #ffffff;
    cursor: pointer;
    font: inherit;
  }

  button:disabled {
    opacity: 0.6;
    cursor: wait;
  }

  @media (prefers-color-scheme: dark) {
    :global(:root) {
      color: #f1f5f9;
      background-color: #0f172a;
    }

    .subtitle,
    .row span,
    .hint,
    .result-label {
      color: #94a3b8;
    }

    .card {
      background: #1e293b;
      border-color: #334155;
    }

    .dialog-result {
      border-top-color: #334155;
    }

    .dialog-error {
      color: #f87171;
    }

    button {
      background: #0f172a;
      color: #f1f5f9;
      border-color: #475569;
    }
  }
</style>
