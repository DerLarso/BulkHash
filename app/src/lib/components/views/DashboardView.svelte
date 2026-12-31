<script lang="ts">
  import { goto } from "$app/navigation";
  import { onMount } from "svelte";
  import type { OpenedFileEntry, RecentFileEntry } from "../../api";
  import { getSectionHref } from "../../navigation";
  import { isMacPlatform } from "../../shortcuts";
  import { getAppStores } from "../../stores";
  import { formatAlgorithmName, getBaseName, getParentDir, normalizePathKey } from "../../utils/paths";
  import {
    Badge,
    Button,
    Card,
    DropZone,
    EmptyState,
    RevealInExplorerButton,
    SectionHeader,
  } from "../ui";

  type RecentFilterTab = "snapshot" | "directory";

  const { app, i18n, settings, shortcuts, workspace } = getAppStores();

  let searchQuery = $state("");
  let activeTab = $state<RecentFilterTab>("snapshot");
  let pruning = $state(false);
  let clearing = $state(false);
  let busyRecentKey = $state<string | null>(null);
  let nowMs = $state(Date.now());

  const isMac = $derived(isMacPlatform(app.info?.platform.os));

  const recentSnapshots = $derived(
    settings.recentFiles.filter((entry) => entry.kind === "snapshot"),
  );

  const recentDirectories = $derived(
    settings.recentFiles.filter((entry) => entry.kind === "directory"),
  );

  const effectiveTab = $derived<RecentFilterTab>(
    activeTab === "directory" && recentDirectories.length === 0 ? "snapshot" : activeTab,
  );

  const activeRecentList = $derived(
    effectiveTab === "snapshot" ? recentSnapshots : recentDirectories,
  );

  const filteredRecentList = $derived.by(() => {
    const query = searchQuery.trim().toLowerCase();
    if (!query) {
      return activeRecentList;
    }
    return activeRecentList.filter((entry) => {
      const label = (entry.label ?? getBaseName(entry.path)).toLowerCase();
      return label.includes(query) || entry.path.toLowerCase().includes(query);
    });
  });

  const pinnedSnapshotCount = $derived(
    recentSnapshots.filter((entry) => entry.pinned).length,
  );

  const hasUnpinnedRecent = $derived(
    settings.recentFiles.some((entry) => !entry.pinned),
  );

  const loadedPathSet = $derived(
    new Set(
      workspace.loadedSnapshots
        .map((snap) => (snap.source_path ? normalizePathKey(snap.source_path) : ""))
        .filter(Boolean),
    ),
  );

  const hasActiveSession = $derived(
    workspace.activeScans.length > 0 ||
      workspace.loadedSnapshots.length > 0 ||
      workspace.loadedDiffs.length > 0,
  );

  const recentSubtitle = $derived.by(() => {
    if (effectiveTab === "directory") {
      return i18n.t(
        recentDirectories.length === 1
          ? "dashboard.recent.directoryCountOne"
          : "dashboard.recent.directoryCount",
        {
          count: i18n.formatNumber(recentDirectories.length),
        },
      );
    }
    if (recentSnapshots.length === 0) {
      return i18n.t("dashboard.recent.subtitleEmpty");
    }
    if (pinnedSnapshotCount > 0) {
      return i18n.t(
        recentSnapshots.length === 1
          ? "dashboard.recent.subtitleWithPinnedOne"
          : "dashboard.recent.subtitleWithPinned",
        {
          count: i18n.formatNumber(recentSnapshots.length),
          pinned: i18n.formatNumber(pinnedSnapshotCount),
        },
      );
    }
    return i18n.t(
      recentSnapshots.length === 1
        ? "dashboard.recent.subtitleCountOne"
        : "dashboard.recent.subtitleCount",
      {
        count: i18n.formatNumber(recentSnapshots.length),
      },
    );
  });

  const scannerShortcut = $derived(shortcuts.formatForDisplay("nav.scanner", i18n.locale, isMac));
  const openShortcut = $derived(
    shortcuts.formatForDisplay("action.openSnapshot", i18n.locale, isMac),
  );
  const diffShortcut = $derived(shortcuts.formatForDisplay("nav.diff", i18n.locale, isMac));
  const monitorShortcut = $derived(shortcuts.formatForDisplay("nav.monitor", i18n.locale, isMac));

  function entryKey(entry: RecentFileEntry): string {
    return `${entry.kind}:${normalizePathKey(entry.path)}`;
  }

  function isLoaded(entry: RecentFileEntry): boolean {
    return entry.kind === "snapshot" && loadedPathSet.has(normalizePathKey(entry.path));
  }

  function isOpeningEntry(entry: RecentFileEntry): boolean {
    return (
      workspace.openingSnapshotPath !== null &&
      normalizePathKey(workspace.openingSnapshotPath) === normalizePathKey(entry.path)
    );
  }

  async function handleOpenRecent(entry: RecentFileEntry) {
    if (entry.kind === "snapshot") {
      await workspace.openSnapshot(entry.path);
      return;
    }
    workspace.setStagedScanTarget(entry.path, entry.kind === "file" ? "file" : "directory");
    await goto(getSectionHref("scanner"));
  }

  async function handleTogglePin(entry: RecentFileEntry) {
    const key = entryKey(entry);
    busyRecentKey = key;
    try {
      const updated = await settings.togglePinRecent({
        path: entry.path,
        kind: entry.kind,
        pinned: !entry.pinned,
      });
      if (!updated && settings.error) {
        workspace.notify({
          tone: "danger",
          title: i18n.t("dashboard.recent.actionErrorTitle"),
          message: settings.error,
        });
      }
    } finally {
      if (busyRecentKey === key) {
        busyRecentKey = null;
      }
    }
  }

  async function handleRemoveRecent(entry: RecentFileEntry) {
    const key = entryKey(entry);
    busyRecentKey = key;
    try {
      const updated = await settings.removeRecent({
        path: entry.path,
        kind: entry.kind,
      });
      if (!updated && settings.error) {
        workspace.notify({
          tone: "danger",
          title: i18n.t("dashboard.recent.actionErrorTitle"),
          message: settings.error,
        });
      }
    } finally {
      if (busyRecentKey === key) {
        busyRecentKey = null;
      }
    }
  }

  async function handlePruneMissing() {
    pruning = true;
    try {
      const result = await settings.pruneMissingRecent(true);
      if (!result) {
        if (settings.error) {
          workspace.notify({
            tone: "danger",
            title: i18n.t("dashboard.recent.actionErrorTitle"),
            message: settings.error,
          });
        }
        return;
      }
      if (result.removed_count > 0) {
        workspace.notify({
          tone: "info",
          title: i18n.t("dashboard.recent.prunedTitle"),
          message: i18n.t("dashboard.recent.prunedMessage", {
            count: i18n.formatNumber(result.removed_count),
          }),
        });
      } else {
        workspace.notify({
          tone: "neutral",
          title: i18n.t("dashboard.recent.pruneNoneTitle"),
          message: i18n.t("dashboard.recent.pruneNoneMessage"),
        });
      }
    } finally {
      pruning = false;
    }
  }

  async function handleClearUnpinned() {
    clearing = true;
    try {
      const updated = await settings.clearRecent(true);
      if (updated) {
        searchQuery = "";
        workspace.notify({
          tone: "info",
          title: i18n.t("dashboard.recent.clearedTitle"),
          message:
            pinnedSnapshotCount > 0
              ? i18n.t("dashboard.recent.clearedKeepPinnedMessage")
              : i18n.t("dashboard.recent.clearedMessage"),
        });
      } else if (settings.error) {
        workspace.notify({
          tone: "danger",
          title: i18n.t("dashboard.recent.actionErrorTitle"),
          message: settings.error,
        });
      }
    } finally {
      clearing = false;
    }
  }

  async function handleOpenedExternalEntry(entry: OpenedFileEntry) {
    app.dismissOpenedFile(entry.path);
    if (entry.is_snapshot) {
      await workspace.openSnapshot(entry.path);
    } else {
      workspace.setStagedScanTarget(entry.path, entry.kind === "file" ? "file" : "directory");
      await goto(getSectionHref("scanner"));
    }
  }

  onMount(() => {
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 60_000);
    return () => clearInterval(timer);
  });
</script>

<SectionHeader
  title={i18n.t("dashboard.title")}
  description={i18n.t("dashboard.description")}
>
  {#snippet actions()}
    {#if app.connection === "error"}
      <Button variant="secondary" size="sm" onclick={() => void app.bootstrap()}>
        {i18n.t("common.reconnect")}
      </Button>
    {/if}
  {/snippet}
</SectionHeader>

<div class="dashboard-stack">
  {#if app.openedFiles.length > 0}
    <Card
      title={i18n.t("dashboard.externalFiles.title")}
      subtitle={i18n.t("dashboard.externalFiles.subtitle")}
      padding="sm"
    >
      <ul class="external-list">
        {#each app.openedFiles as entry (`${entry.source}:${entry.path}`)}
          <li class="external-row">
            <div class="external-main">
              <span class="external-name">{getBaseName(entry.path)}</span>
              <code class="path-sub" title={entry.path}>{entry.path}</code>
            </div>
            <div class="external-actions">
              <RevealInExplorerButton path={entry.path} variant="icon" />
              <Button
                variant="primary"
                size="sm"
                onclick={() => void handleOpenedExternalEntry(entry)}
              >
                {entry.is_snapshot
                  ? i18n.t("dashboard.externalFiles.openSnapshot")
                  : i18n.t("dashboard.externalFiles.openInScanner")}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                onclick={() => app.dismissOpenedFile(entry.path)}
              >
                {i18n.t("common.close")}
              </Button>
            </div>
          </li>
        {/each}
      </ul>
    </Card>
  {/if}

  <section class="quick-grid" aria-label={i18n.t("dashboard.quickStart.ariaLabel")}>
    <button
      type="button"
      class="quick-tile is-primary"
      onclick={() => void goto(getSectionHref("scanner"))}
    >
      <div class="tile-top">
        <span class="tile-icon tone-accent" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <path d="M3 7V5a2 2 0 0 1 2-2h2" />
            <path d="M17 3h2a2 2 0 0 1 2 2v2" />
            <path d="M21 17v2a2 2 0 0 1-2 2h-2" />
            <path d="M7 21H5a2 2 0 0 1-2-2v-2" />
            <path d="M7 12h10" />
          </svg>
        </span>
        {#if scannerShortcut}
          <kbd class="kbd-hint mono">{scannerShortcut}</kbd>
        {/if}
      </div>
      <div class="tile-copy">
        <span class="tile-title">{i18n.t("dashboard.quickStart.scanTitle")}</span>
        <span class="tile-desc">{i18n.t("dashboard.quickStart.scanDescription")}</span>
      </div>
    </button>

    <button
      type="button"
      class="quick-tile"
      disabled={workspace.openingSnapshotPath !== null}
      onclick={() => void workspace.openSnapshot()}
    >
      <div class="tile-top">
        <span class="tile-icon tone-info" aria-hidden="true">
          {#if workspace.openingSnapshotPath !== null}
            <span class="tile-spinner"></span>
          {:else}
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z" />
              <path d="M12 10v6" />
              <path d="m9 13 3-3 3 3" />
            </svg>
          {/if}
        </span>
        {#if openShortcut}
          <kbd class="kbd-hint mono">{openShortcut}</kbd>
        {/if}
      </div>
      <div class="tile-copy">
        <span class="tile-title">{i18n.t("dashboard.quickStart.openTitle")}</span>
        <span class="tile-desc">{i18n.t("dashboard.quickStart.openDescription")}</span>
      </div>
    </button>

    <button
      type="button"
      class="quick-tile"
      onclick={() => void goto(getSectionHref("diff"))}
    >
      <div class="tile-top">
        <span class="tile-icon tone-success" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="6" cy="6" r="3" />
            <circle cx="18" cy="18" r="3" />
            <path d="M13 6h3a2 2 0 0 1 2 2v7" />
            <path d="M11 18H8a2 2 0 0 1-2-2V9" />
          </svg>
        </span>
        {#if diffShortcut}
          <kbd class="kbd-hint mono">{diffShortcut}</kbd>
        {/if}
      </div>
      <div class="tile-copy">
        <span class="tile-title">{i18n.t("dashboard.quickStart.diffTitle")}</span>
        <span class="tile-desc">{i18n.t("dashboard.quickStart.diffDescription")}</span>
      </div>
    </button>

    <button
      type="button"
      class="quick-tile"
      onclick={() => void goto(getSectionHref("monitor"))}
    >
      <div class="tile-top">
        <span class="tile-icon tone-neutral" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
          </svg>
        </span>
        {#if monitorShortcut}
          <kbd class="kbd-hint mono">{monitorShortcut}</kbd>
        {/if}
      </div>
      <div class="tile-copy">
        <span class="tile-title">{i18n.t("dashboard.quickStart.monitorTitle")}</span>
        <span class="tile-desc">{i18n.t("dashboard.quickStart.monitorDescription")}</span>
      </div>
    </button>
  </section>

  <DropZone accept="any" variant="compact" />

  {#if hasActiveSession}
    <section class="session-strip" aria-label={i18n.t("dashboard.session.ariaLabel")}>
      <span class="session-label">{i18n.t("dashboard.session.label")}</span>
      <div class="session-chips">
        {#if workspace.activeScans.length > 0}
          <button
            type="button"
            class="session-chip"
            onclick={() => void goto(getSectionHref("scanner"))}
          >
            <Badge tone="info" dot>
              {i18n.t("dashboard.session.activeScans", {
                count: i18n.formatNumber(workspace.activeScans.length),
              })}
            </Badge>
          </button>
        {/if}
        {#if workspace.loadedSnapshots.length > 0}
          <button
            type="button"
            class="session-chip"
            onclick={() => void goto(getSectionHref("explorer"))}
          >
            <Badge tone="success">
              {i18n.t("dashboard.session.loadedSnapshots", {
                count: i18n.formatNumber(workspace.loadedSnapshots.length),
              })}
            </Badge>
          </button>
        {/if}
        {#if workspace.loadedDiffs.length > 0}
          <button
            type="button"
            class="session-chip"
            onclick={() => void goto(getSectionHref("diff"))}
          >
            <Badge tone="neutral">
              {i18n.t("dashboard.session.loadedDiffs", {
                count: i18n.formatNumber(workspace.loadedDiffs.length),
              })}
            </Badge>
          </button>
        {/if}
      </div>
    </section>
  {/if}

  <Card title={i18n.t("dashboard.recent.title")} subtitle={recentSubtitle} fill>
    {#snippet actions()}
      {#if recentDirectories.length > 0}
        <div class="segment-group" role="tablist" aria-label={i18n.t("dashboard.recent.filterKind")}>
          <button
            type="button"
            role="tab"
            class={["segment-btn", { "is-active": effectiveTab === "snapshot" }]}
            aria-selected={effectiveTab === "snapshot"}
            onclick={() => {
              activeTab = "snapshot";
              searchQuery = "";
            }}
          >
            {i18n.t("dashboard.recent.tabSnapshots")}
            <span class="segment-count">{i18n.formatNumber(recentSnapshots.length)}</span>
          </button>
          <button
            type="button"
            role="tab"
            class={["segment-btn", { "is-active": effectiveTab === "directory" }]}
            aria-selected={effectiveTab === "directory"}
            onclick={() => {
              activeTab = "directory";
              searchQuery = "";
            }}
          >
            {i18n.t("dashboard.recent.tabDirectories")}
            <span class="segment-count">{i18n.formatNumber(recentDirectories.length)}</span>
          </button>
        </div>
      {/if}

      {#if settings.recentFiles.length > 0}
        <Button
          variant="ghost"
          size="sm"
          loading={pruning}
          disabled={clearing || settings.saving}
          title={i18n.t("dashboard.recent.pruneTitle")}
          onclick={() => void handlePruneMissing()}
        >
          {i18n.t("dashboard.recent.pruneAction")}
        </Button>
        <Button
          variant="ghost"
          size="sm"
          loading={clearing}
          disabled={!hasUnpinnedRecent || pruning || settings.saving}
          title={i18n.t("dashboard.recent.clearTitle")}
          onclick={() => void handleClearUnpinned()}
        >
          {i18n.t("dashboard.recent.clearAction")}
        </Button>
      {/if}
    {/snippet}

    {#if activeRecentList.length > 4}
      <div class="recent-toolbar">
        <div class="search-field">
          <svg class="search-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <circle cx="11" cy="11" r="8" />
            <path d="m21 21-4.3-4.3" />
          </svg>
          <input
            type="search"
            class="search-input"
            placeholder={i18n.t("dashboard.recent.searchPlaceholder")}
            aria-label={i18n.t("dashboard.recent.searchPlaceholder")}
            bind:value={searchQuery}
          />
        </div>
      </div>
    {/if}

    {#if activeRecentList.length === 0}
      <EmptyState
        compact
        title={i18n.t("dashboard.recent.emptyTitle")}
        description={i18n.t("dashboard.recent.emptyDescription")}
      >
        {#snippet icon()}
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round">
            <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
            <polyline points="14 2 14 8 20 8" />
            <path d="M9 15h6" />
            <path d="M9 11h2" />
          </svg>
        {/snippet}
        {#snippet actions()}
          <Button
            variant="primary"
            size="sm"
            loading={workspace.openingSnapshotPath !== null}
            onclick={() => void workspace.openSnapshot()}
          >
            {i18n.t("dashboard.quickStart.openTitle")}
          </Button>
          <Button
            variant="secondary"
            size="sm"
            onclick={() => void goto(getSectionHref("scanner"))}
          >
            {i18n.t("dashboard.quickStart.scanTitle")}
          </Button>
        {/snippet}
      </EmptyState>
    {:else if filteredRecentList.length === 0}
      <div class="filter-empty">
        <p class="filter-empty-text">
          {i18n.t("dashboard.recent.noSearchMatches", { query: searchQuery.trim() })}
        </p>
        <Button variant="ghost" size="sm" onclick={() => (searchQuery = "")}>
          {i18n.t("dashboard.recent.resetFilter")}
        </Button>
      </div>
    {:else}
      <ul class="recent-list">
        {#each filteredRecentList as entry (entryKey(entry))}
          {const key = $derived(entryKey(entry))}
          {const displayName = $derived(entry.label?.trim() || getBaseName(entry.path))}
          {const parentDir = $derived(getParentDir(entry.path))}
          {const algLabel = $derived(formatAlgorithmName(
            entry.algorithm,
            app.info?.capabilities.supported_algorithms,
          ))}
          {const loaded = $derived(isLoaded(entry))}
          {const opening = $derived(isOpeningEntry(entry))}
          {const rowBusy = $derived(busyRecentKey === key || opening)}

          <li class={["recent-row", { "is-pinned": entry.pinned, "is-opening": opening }]}>
            <button
              type="button"
              class="recent-trigger"
              disabled={workspace.openingSnapshotPath !== null && !opening}
              onclick={() => void handleOpenRecent(entry)}
            >
              <span
                class={["recent-icon", { "is-encrypted": entry.encrypted === true }]}
                aria-hidden="true"
              >
                {#if opening}
                  <span class="row-spinner"></span>
                {:else if entry.kind === "directory"}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z" />
                  </svg>
                {:else if entry.encrypted === true}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                    <rect x="4" y="11" width="16" height="10" rx="2" />
                    <path d="M8 11V7a4 4 0 0 1 8 0v4" />
                  </svg>
                {:else}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
                    <polyline points="14 2 14 8 20 8" />
                    <path d="M10 13h4" />
                    <path d="M10 17h4" />
                  </svg>
                {/if}
              </span>

              <span class="recent-info">
                <span class="recent-name-line">
                  <span class="recent-name">{displayName}</span>
                  {#if loaded}
                    <Badge tone="success">{i18n.t("dashboard.recent.loadedBadge")}</Badge>
                  {/if}
                  {#if entry.encrypted === true}
                    <Badge tone="info">{i18n.t("explorer.encryptedBadge")}</Badge>
                  {/if}
                </span>
                <span class="recent-path mono" title={entry.path}>
                  {parentDir || entry.path}
                </span>
              </span>

              <span class="recent-meta">
                {#if algLabel}
                  <span class="meta-pill mono">{algLabel}</span>
                {/if}
                {#if entry.file_count !== null && entry.file_count !== undefined}
                  <span class="meta-text">
                    {i18n.t("explorer.filesCount", {
                      count: i18n.formatNumber(entry.file_count),
                    })}
                  </span>
                {/if}
                <time
                  class="meta-time"
                  datetime={entry.last_opened_at_utc}
                  title={i18n.formatDateTime(entry.last_opened_at_utc, {
                    dateStyle: "medium",
                    timeStyle: "short",
                  })}
                >
                  {i18n.formatRelativeTime(entry.last_opened_at_utc, nowMs)}
                </time>
              </span>
            </button>

            <div class="recent-actions">
              <RevealInExplorerButton path={entry.path} variant="icon" />

              <button
                type="button"
                class={["icon-action", { "is-pinned": entry.pinned }]}
                aria-pressed={entry.pinned}
                aria-label={entry.pinned
                  ? i18n.t("dashboard.recent.unpinAction")
                  : i18n.t("dashboard.recent.pinAction")}
                title={entry.pinned
                  ? i18n.t("dashboard.recent.unpinAction")
                  : i18n.t("dashboard.recent.pinAction")}
                disabled={rowBusy || settings.saving}
                onclick={() => void handleTogglePin(entry)}
              >
                <svg viewBox="0 0 24 24" fill={entry.pinned ? "currentColor" : "none"} stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M12 17v5" />
                  <path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" />
                </svg>
              </button>

              <button
                type="button"
                class="icon-action is-remove"
                aria-label={i18n.t("dashboard.recent.removeAction")}
                title={i18n.t("dashboard.recent.removeAction")}
                disabled={rowBusy || settings.saving}
                onclick={() => void handleRemoveRecent(entry)}
              >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                  <path d="M18 6 6 18" />
                  <path d="m6 6 12 12" />
                </svg>
              </button>
            </div>
          </li>
        {/each}
      </ul>
    {/if}
  </Card>
</div>

<style>
  .dashboard-stack {
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  /* Quick-start tiles */
  .quick-grid {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: var(--space-3);
  }

  .quick-tile {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 10px;
    padding: 14px var(--space-4);
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    box-shadow: var(--shadow-xs);
    text-align: left;
    transition:
      transform var(--transition-fast),
      border-color var(--transition-fast),
      background-color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .quick-tile:hover:not(:disabled) {
    transform: translateY(-1px);
    border-color: var(--border-strong);
    box-shadow: var(--shadow-sm);
  }

  .quick-tile.is-primary:hover:not(:disabled) {
    border-color: var(--accent-border);
  }

  .quick-tile:active:not(:disabled) {
    transform: translateY(0);
  }

  .quick-tile:disabled {
    opacity: 0.65;
    cursor: wait;
  }

  .tile-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .tile-icon {
    width: 34px;
    height: 34px;
    border-radius: var(--radius-md);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tile-icon svg {
    width: 18px;
    height: 18px;
  }

  .tile-icon.tone-accent {
    background-color: var(--accent-soft);
    color: var(--accent-text);
  }

  .tile-icon.tone-info {
    background-color: var(--tone-info-bg);
    color: var(--tone-info);
  }

  .tile-icon.tone-success {
    background-color: var(--tone-success-bg);
    color: var(--tone-success);
  }

  .tile-icon.tone-neutral {
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
  }

  .kbd-hint {
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    color: var(--text-muted);
    font-size: 0.6875rem;
    line-height: 1.4;
    white-space: nowrap;
  }

  .tile-copy {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .tile-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
  }

  .tile-desc {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  .tile-spinner,
  .row-spinner {
    width: 15px;
    height: 15px;
    border-radius: var(--radius-full);
    border: 2px solid currentColor;
    border-right-color: transparent;
    animation: dash-spin 0.65s linear infinite;
  }

  /* Active workspace summary strip */
  .session-strip {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
  }

  .session-label {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
  }

  .session-chips {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .session-chip {
    padding: 0;
    border: none;
    background: transparent;
    border-radius: var(--radius-full);
    transition: opacity var(--transition-fast);
  }

  .session-chip:hover {
    opacity: 0.82;
  }

  /* Externally opened OS files banner */
  .external-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .external-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
  }

  .external-main {
    min-width: 0;
    flex: 1 1 240px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .external-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .path-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .external-actions {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  /* Segmented kind toggle */
  .segment-group {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
  }

  .segment-btn {
    height: 26px;
    padding: 0 var(--space-2);
    border: none;
    border-radius: calc(var(--radius-md) - 2px);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    line-height: 1;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .segment-btn:hover {
    color: var(--text-primary);
  }

  .segment-btn.is-active {
    background-color: var(--bg-surface);
    color: var(--text-primary);
    box-shadow: var(--shadow-xs);
  }

  .segment-count {
    font-size: var(--text-xs);
    line-height: 1;
    font-variant-numeric: tabular-nums;
    color: var(--text-muted);
  }

  /* Search toolbar */
  .recent-toolbar {
    margin-bottom: var(--space-3);
  }

  .search-field {
    position: relative;
    display: flex;
    align-items: center;
    max-width: 340px;
  }

  .search-icon {
    position: absolute;
    left: 10px;
    width: 15px;
    height: 15px;
    color: var(--text-muted);
    pointer-events: none;
  }

  .search-input {
    width: 100%;
    height: 34px;
    padding: 0 var(--space-3) 0 32px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-canvas);
    color: var(--text-primary);
    font-size: var(--text-xs);
    transition: border-color var(--transition-fast), background-color var(--transition-fast);
  }

  .search-input::placeholder {
    color: var(--text-muted);
  }

  .search-input:focus {
    outline: none;
    border-color: var(--accent);
    background-color: var(--bg-surface);
    box-shadow: var(--focus-ring);
  }

  /* Recent snapshot rows */
  .recent-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .recent-row {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    border-radius: var(--radius-md);
    border: 1px solid transparent;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast);
  }

  .recent-row:hover {
    background-color: var(--bg-subtle);
  }

  .recent-row.is-pinned {
    background-color: color-mix(in srgb, var(--accent-soft) 45%, transparent);
    border-color: color-mix(in srgb, var(--accent-border) 55%, transparent);
  }

  .recent-row.is-pinned:hover {
    background-color: color-mix(in srgb, var(--accent-soft) 72%, transparent);
  }

  .recent-trigger {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-2) var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius-md);
    background: transparent;
    text-align: left;
  }

  .recent-trigger:disabled {
    cursor: wait;
    opacity: 0.7;
  }

  .recent-icon {
    width: 34px;
    height: 34px;
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .recent-row.is-pinned .recent-icon {
    background-color: var(--bg-surface);
    color: var(--accent-text);
  }

  .recent-icon.is-encrypted {
    background-color: var(--tone-info-bg);
    color: var(--tone-info);
  }

  .recent-icon svg {
    width: 17px;
    height: 17px;
  }

  .recent-info {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .recent-name-line {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    flex-wrap: wrap;
  }

  .recent-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .recent-path {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .recent-meta {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    flex-shrink: 0;
    padding-left: var(--space-2);
  }

  .meta-pill {
    padding: 2px 7px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    font-size: 0.6875rem;
    font-weight: 500;
    white-space: nowrap;
  }

  .meta-text,
  .meta-time {
    font-size: var(--text-xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .recent-actions {
    display: flex;
    align-items: center;
    gap: 2px;
    padding-right: var(--space-2);
    flex-shrink: 0;
  }

  .icon-action {
    width: 30px;
    height: 30px;
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    opacity: 0.55;
    transition:
      opacity var(--transition-fast),
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .recent-row:hover .icon-action,
  .recent-row:focus-within .icon-action,
  .icon-action.is-pinned {
    opacity: 1;
  }

  .icon-action:hover:not(:disabled) {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .icon-action.is-pinned {
    color: var(--accent-text);
  }

  .icon-action.is-remove:hover:not(:disabled) {
    background-color: var(--tone-danger-bg);
    color: var(--tone-danger);
  }

  .icon-action:disabled {
    opacity: 0.35;
    cursor: not-allowed;
  }

  .icon-action svg {
    width: 15px;
    height: 15px;
  }

  .filter-empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-6) var(--space-4);
    text-align: center;
  }

  .filter-empty-text {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  @keyframes dash-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (max-width: 960px) {
    .quick-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .meta-text {
      display: none;
    }
  }

  @media (max-width: 560px) {
    .quick-grid {
      grid-template-columns: minmax(0, 1fr);
    }

    .recent-meta {
      display: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .quick-tile {
      transition: none;
    }
  }
</style>
