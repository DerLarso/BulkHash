<script lang="ts">
  import { getAppStores } from "../../stores";
  import { Badge, Button, Card, EmptyState, SectionHeader } from "../ui";

  const { app, settings, theme, workspace } = getAppStores();

  let refreshing = $state(false);

  const activeAlgorithm = $derived(
    settings.settings?.default_algorithm ?? app.info?.capabilities.default_algorithm ?? "Blake3",
  );

  const activeThemeLabel = $derived.by(() => {
    const resolvedLabel = theme.resolved === "dark" ? "Dunkel" : "Hell";
    if (theme.mode === "system") {
      return `System (${resolvedLabel})`;
    }
    return resolvedLabel;
  });

  async function handleRefresh() {
    if (refreshing) {
      return;
    }
    refreshing = true;
    try {
      const updated = await app.refreshStatus();
      if (updated) {
        workspace.notify({
          tone: "success",
          title: "Status aktualisiert",
          message: `${updated.loaded_snapshot_count} Snapshots · ${updated.loaded_diff_count} Diffs im Speicher`,
        });
      }
    } finally {
      refreshing = false;
    }
  }
</script>

<SectionHeader
  title="Arbeitsbereich"
  description="Svelte 5 & TypeScript Basis-Architektur mit reaktivem State-Management und Tauri-IPC."
>
  {#snippet actions()}
    {#if app.isReady}
      <Button variant="secondary" size="sm" loading={refreshing} onclick={handleRefresh}>
        Status aktualisieren
      </Button>
    {:else if app.connection === "error"}
      <Button variant="primary" size="sm" onclick={() => void app.bootstrap()}>
        Erneut verbinden
      </Button>
    {/if}
  {/snippet}
</SectionHeader>

{#if app.isLoading}
  <EmptyState
    title="Verbinde mit Rust-Backend…"
    description="Initialisiere Laufzeitstatus, lokale Einstellungen und Tauri-Ereigniskanäle."
  />
{:else if app.connection === "error"}
  <EmptyState
    tone="error"
    title="IPC-Verbindung fehlgeschlagen"
    description={app.error ?? "Das Tauri-Backend konnte nicht erreicht werden."}
  >
    {#snippet actions()}
      <Button variant="primary" onclick={() => void app.bootstrap()}>Erneut prüfen</Button>
    {/snippet}
  </EmptyState>
{:else if app.isBrowserPreview}
  <EmptyState
    title="Browser-Vorschau aktiv"
    description="Die Oberfläche läuft außerhalb der Tauri-Desktop-Runtime. Starte die App mit `bun run tauri dev`, um alle nativen Rust-Kommandos zu nutzen."
  />
{:else if app.info && app.status}
  <div class="metrics-grid">
    <div class="metric-tile">
      <span class="metric-label">Backend</span>
      <div class="metric-value-row">
        <strong class="metric-value">
          {app.status.initialized && app.pingResult === "pong" ? "Bereit" : "Initialisiert"}
        </strong>
        <Badge tone="success" dot>IPC</Badge>
      </div>
    </div>

    <div class="metric-tile">
      <span class="metric-label">Standard-Algorithmus</span>
      <strong class="metric-value mono">{activeAlgorithm}</strong>
    </div>

    <div class="metric-tile">
      <span class="metric-label">CPU-Threads</span>
      <strong class="metric-value">
        {app.info.platform.default_rayon_threads}
        <span class="metric-sub">/ {app.info.platform.available_parallelism}</span>
      </strong>
    </div>

    <div class="metric-tile">
      <span class="metric-label">Aktive Sitzung</span>
      <strong class="metric-value">
        {workspace.loadedSnapshots.length}
        <span class="metric-sub">Snapshots · {workspace.loadedDiffs.length} Diffs</span>
      </strong>
    </div>
  </div>

  <div class="details-grid">
    <Card
      title="Laufzeit & Format"
      subtitle="Vom Rust-Backend gemeldete Fähigkeiten und Systemumgebung"
    >
      <dl class="kv-list">
        <div class="kv-row">
          <dt>Plattform</dt>
          <dd class="mono">{app.info.platform.os} ({app.info.platform.arch})</dd>
        </div>
        <div class="kv-row">
          <dt>Archivformat</dt>
          <dd class="mono">
            .{app.info.capabilities.file_extension} v{app.info.capabilities.current_version}
            (ab v{app.info.capabilities.min_supported_version})
          </dd>
        </div>
        <div class="kv-row">
          <dt>Verschlüsselung</dt>
          <dd>
            <Badge tone={app.info.capabilities.supports_encryption ? "info" : "neutral"}>
              {app.info.capabilities.supports_encryption ? "AES-GCM verfügbar" : "Deaktiviert"}
            </Badge>
          </dd>
        </div>
        {#if app.fileAssociation}
          <div class="kv-row">
            <dt>Dateityp-Verknüpfung</dt>
            <dd>
              <Badge tone={app.fileAssociation.registered ? "success" : "warning"} dot>
                {app.fileAssociation.registered ? "Registriert" : "Nicht registriert"}
              </Badge>
            </dd>
          </div>
        {/if}
      </dl>

      <div class="algo-block">
        <span class="block-label">Unterstützte Hash-Verfahren</span>
        <div class="badge-list">
          {#each app.info.capabilities.supported_algorithms as algo (algo.id)}
            <Badge tone={algo.id === activeAlgorithm ? "info" : "neutral"}>
              {algo.name}
            </Badge>
          {/each}
        </div>
      </div>
    </Card>

    <Card
      title="Lokaler Zustand"
      subtitle="Synchronisiert über SettingsStore & WorkspaceStore"
    >
      <dl class="kv-list">
        <div class="kv-row">
          <dt>Design</dt>
          <dd>{activeThemeLabel}</dd>
        </div>
        <div class="kv-row">
          <dt>Konfiguration</dt>
          <dd>
            <Badge tone={settings.persisted ? "success" : "neutral"}>
              {settings.persisted ? "settings.json aktiv" : "In-Memory"}
            </Badge>
          </dd>
        </div>
        <div class="kv-row">
          <dt>Aktive Scans</dt>
          <dd>{workspace.activeScans.length}</dd>
        </div>
        <div class="kv-row">
          <dt>Zuletzt verwendet</dt>
          <dd>{settings.recentFiles.length} Einträge</dd>
        </div>
        <div class="kv-row">
          <dt>Benachrichtigungen</dt>
          <dd>
            {#if settings.notificationPermission}
              <Badge tone={settings.notificationPermission.granted ? "success" : "neutral"}>
                {settings.notificationPermission.granted
                  ? "Erlaubt"
                  : settings.notificationPermission.permission}
              </Badge>
            {:else}
              <span class="muted">Unbekannt</span>
            {/if}
          </dd>
        </div>
      </dl>

      {#if app.openedFiles.length > 0}
        <div class="opened-block">
          <span class="block-label">Übergebene Dateien ({app.openedFiles.length})</span>
          <ul class="path-list">
            {#each app.openedFiles as entry (entry.source + ":" + entry.path)}
              <li>
                <code class="path-code">{entry.path}</code>
                <Badge tone="neutral">{entry.kind}</Badge>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </Card>
  </div>
{/if}

<style>
  .metrics-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }

  .metric-tile {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-4) var(--space-5);
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    box-shadow: var(--shadow-xs);
  }

  .metric-label {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-muted);
  }

  .metric-value-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .metric-value {
    font-size: var(--text-lg);
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.015em;
  }

  .metric-sub {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-muted);
  }

  .details-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
    gap: var(--space-4);
  }

  .kv-list {
    margin: 0;
    display: flex;
    flex-direction: column;
  }

  .kv-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
    padding: var(--space-2) 0;
    border-bottom: 1px solid var(--border-subtle);
    font-size: var(--text-sm);
  }

  .kv-row:last-child {
    border-bottom: none;
  }

  .kv-row dt {
    color: var(--text-secondary);
  }

  .kv-row dd {
    margin: 0;
    font-weight: 500;
    color: var(--text-primary);
    text-align: right;
  }

  .algo-block,
  .opened-block {
    margin-top: var(--space-4);
    padding-top: var(--space-4);
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .block-label {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-muted);
  }

  .badge-list {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .path-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .path-list li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background-color: var(--bg-subtle);
  }

  .path-code {
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .muted {
    color: var(--text-muted);
  }
</style>
