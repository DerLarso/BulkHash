<script lang="ts">
  import type { Snippet } from "svelte";
  import { getAppStores } from "../../stores";
  import { durationToMs, type MetaData } from "../../types";
  import { formatAlgorithmName } from "../../utils/paths";
  import Badge from "./Badge.svelte";
  import Button from "./Button.svelte";
  import Card from "./Card.svelte";
  import RevealInExplorerButton from "./RevealInExplorerButton.svelte";

  interface Props {
    /** Display name of the snapshot's root directory. */
    rootName: string;
    /** Optional custom card title (defaults to `rootName`). */
    title?: string;
    /** Snapshot metadata (`meta.json`). */
    meta: MetaData;
    /** SHA-256 checksum of the snapshot tree (`hash.sha256`). */
    treeHash: string;
    /** Total file entries in the snapshot tree. */
    fileCount?: number;
    /** Successfully hashed file entries (defaults to `meta.files_hashed`). */
    hashedFileCount?: number;
    /** Count of files with read/hash errors (default: `0`). */
    errorCount?: number;
    /** Total size in bytes across hashed files (falls back to `meta.total_size`). */
    totalSize?: number | null;
    /** On-disk `.hashed` archive path, if saved or loaded from a file. */
    archivePath?: string | null;
    /** Optional count of skipped entries (ignored + hidden) right after a scan. */
    skippedCount?: number | null;
    /** Optional override for encrypted state (defaults to `Boolean(meta.encryption)`). */
    encrypted?: boolean;
    /** Optional action buttons rendered in the card header. */
    actions?: Snippet;
  }

  let {
    rootName,
    title,
    meta,
    treeHash,
    fileCount,
    hashedFileCount,
    errorCount = 0,
    totalSize,
    archivePath = null,
    skippedCount = null,
    encrypted,
    actions,
  }: Props = $props();

  const { app, i18n } = getAppStores();

  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;

  $effect(() => {
    return () => {
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
    };
  });

  const resolvedTitle = $derived(title?.trim() || rootName);
  const algorithmLabel = $derived(
    formatAlgorithmName(meta.algorithm ?? "Blake3", app.info?.capabilities.supported_algorithms),
  );
  const resolvedSubtitle = $derived(
    title && title.trim() !== rootName
      ? `${rootName} · ${i18n.t("snapshotMeta.subtitle", { version: meta.version, algorithm: algorithmLabel })}`
      : i18n.t("snapshotMeta.subtitle", { version: meta.version, algorithm: algorithmLabel }),
  );

  const normalizedOs = $derived(meta.os.trim().toLowerCase());
  const osFamily = $derived.by<"linux" | "windows" | "macos" | "other">(() => {
    if (normalizedOs.includes("linux")) return "linux";
    if (normalizedOs.includes("win")) return "windows";
    if (normalizedOs.includes("mac") || normalizedOs.includes("darwin")) return "macos";
    return "other";
  });

  const osLabel = $derived.by(() => {
    if (osFamily === "linux") return "Linux";
    if (osFamily === "windows") return "Windows";
    if (osFamily === "macos") return "macOS";
    const trimmed = meta.os.trim();
    return trimmed ? trimmed[0].toUpperCase() + trimmed.slice(1) : i18n.t("common.unknown");
  });

  const durationText = $derived(i18n.formatDurationMs(durationToMs(meta.hash_time)));
  const createdText = $derived(
    i18n.formatDateTime(meta.date_utc, {
      dateStyle: "medium",
      timeStyle: "short",
    }),
  );

  const resolvedHashedCount = $derived(hashedFileCount ?? meta.files_hashed);
  const resolvedTotalCount = $derived(fileCount ?? resolvedHashedCount);
  const resolvedTotalSize = $derived(totalSize ?? meta.total_size ?? null);
  const isEncrypted = $derived(encrypted ?? Boolean(meta.encryption));

  const hiddenFiltered = $derived(
    Boolean(
      meta.hidden_filter &&
        (meta.hidden_filter.exclude_dotfiles ||
          meta.hidden_filter.exclude_os_hidden ||
          meta.hidden_filter.exclude_system_files),
    ),
  );
  const ignorePatternCount = $derived(meta.ignore_list?.patterns.length ?? 0);

  async function handleCopyChecksum() {
    if (!treeHash || typeof navigator === "undefined" || !navigator.clipboard) {
      return;
    }
    try {
      await navigator.clipboard.writeText(treeHash);
      copied = true;
      if (copyTimer !== null) {
        clearTimeout(copyTimer);
      }
      copyTimer = setTimeout(() => {
        copied = false;
        copyTimer = null;
      }, 2_000);
    } catch {
      // Clipboard unavailable.
    }
  }
</script>

<Card title={resolvedTitle} subtitle={resolvedSubtitle} {actions}>
  <div class="meta-body">
    <div class="meta-grid">
      <!-- Operating System -->
      <div class="meta-tile">
        <span class="tile-icon" aria-hidden="true">
          {#if osFamily === "windows"}
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <rect x="3" y="3" width="8" height="8" rx="1" />
              <rect x="13" y="3" width="8" height="8" rx="1" />
              <rect x="3" y="13" width="8" height="8" rx="1" />
              <rect x="13" y="13" width="8" height="8" rx="1" />
            </svg>
          {:else if osFamily === "macos"}
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <rect x="2" y="4" width="20" height="13" rx="2" />
              <path d="M8 21h8" />
              <path d="M12 17v4" />
            </svg>
          {:else}
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="4 17 10 11 4 5" />
              <line x1="12" x2="20" y1="19" y2="19" />
            </svg>
          {/if}
        </span>
        <div class="tile-copy">
          <span class="tile-label">{i18n.t("snapshotMeta.osLabel")}</span>
          <span class="tile-value">{osLabel}</span>
        </div>
      </div>

      <!-- Scan Duration -->
      <div class="meta-tile">
        <span class="tile-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <circle cx="12" cy="12" r="9" />
            <polyline points="12 7 12 12 15.5 14" />
          </svg>
        </span>
        <div class="tile-copy">
          <span class="tile-label">{i18n.t("snapshotMeta.durationLabel")}</span>
          <span class="tile-value mono">{durationText}</span>
        </div>
      </div>

      <!-- Created Date -->
      <div class="meta-tile">
        <span class="tile-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <rect x="3" y="4" width="18" height="18" rx="2" />
            <line x1="16" x2="16" y1="2" y2="6" />
            <line x1="8" x2="8" y1="2" y2="6" />
            <line x1="3" x2="21" y1="10" y2="10" />
          </svg>
        </span>
        <div class="tile-copy">
          <span class="tile-label">{i18n.t("snapshotMeta.createdLabel")}</span>
          <span class="tile-value" title={meta.date_utc}>{createdText}</span>
        </div>
      </div>

      <!-- Files & Size -->
      <div class="meta-tile">
        <span class="tile-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
            <polyline points="14 2 14 8 20 8" />
          </svg>
        </span>
        <div class="tile-copy">
          <span class="tile-label">{i18n.t("snapshotMeta.filesLabel")}</span>
          <span class="tile-value mono">
            {#if resolvedTotalCount !== resolvedHashedCount}
              {i18n.formatNumber(resolvedHashedCount)} / {i18n.formatNumber(resolvedTotalCount)}
            {:else}
              {i18n.t("snapshotMeta.filesValue", {
                count: i18n.formatNumber(resolvedHashedCount),
              })}
            {/if}
          </span>
          {#if resolvedTotalSize !== null}
            <span class="tile-sub mono">{i18n.formatBytes(resolvedTotalSize)}</span>
          {/if}
        </div>
      </div>
    </div>

    <!-- Snapshot Checksum (SHA-256) -->
    <div class="checksum-box">
      <div class="checksum-main">
        <span class="checksum-label">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10Z" />
            <path d="m9 12 2 2 4-4" />
          </svg>
          <span>{i18n.t("snapshotMeta.checksumLabel")}</span>
        </span>
        <code class="checksum-value selectable" title={treeHash}>{treeHash}</code>
      </div>
      <Button variant="secondary" size="sm" onclick={() => void handleCopyChecksum()}>
        {copied ? i18n.t("scanner.result.copied") : i18n.t("scanner.result.copyHash")}
      </Button>
    </div>

    <!-- Compact Metadata Badges -->
    <div class="meta-badges">
      <Badge tone={isEncrypted ? "info" : "neutral"}>
        {isEncrypted
          ? i18n.t("snapshotMeta.encryptedCipher")
          : i18n.t("snapshotMeta.unencrypted")}
      </Badge>

      {#if meta.compression}
        <Badge tone="neutral">
          {meta.compression.method === "stored" || meta.compression.level === 0
            ? i18n.t("snapshotMeta.compressionStored")
            : i18n.t("snapshotMeta.compressionLevel", { level: meta.compression.level })}
        </Badge>
      {/if}

      {#if !archivePath}
        <Badge tone="neutral">{i18n.t("snapshotMeta.inMemoryOnly")}</Badge>
      {/if}

      {#if meta.migrated_from != null}
        <Badge tone="info">
          {i18n.t("snapshotMeta.migratedFrom", { version: meta.migrated_from })}
        </Badge>
      {/if}

      {#if ignorePatternCount > 0}
        <Badge tone="neutral">
          {i18n.t("snapshotMeta.ignoreRules", { count: i18n.formatNumber(ignorePatternCount) })}
        </Badge>
      {/if}

      {#if hiddenFiltered}
        <Badge tone="neutral">{i18n.t("snapshotMeta.hiddenFiltered")}</Badge>
      {/if}

      {#if skippedCount != null && skippedCount > 0}
        <Badge tone="neutral">
          {i18n.t("snapshotMeta.skippedCount", { count: i18n.formatNumber(skippedCount) })}
        </Badge>
      {/if}

      {#if errorCount > 0}
        <Badge tone="danger">
          {i18n.t("snapshotMeta.errorsCount", { count: i18n.formatNumber(errorCount) })}
        </Badge>
      {/if}
    </div>

    {#if archivePath}
      <div class="archive-row">
        <span class="archive-label">{i18n.t("snapshotMeta.archivePathLabel")}</span>
        <code class="archive-path selectable" title={archivePath}>{archivePath}</code>
        <RevealInExplorerButton path={archivePath} variant="chip" />
      </div>
    {/if}
  </div>
</Card>

<style>
  .meta-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .meta-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
    gap: var(--space-2);
  }

  .meta-tile {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    min-width: 0;
  }

  .tile-icon {
    width: 32px;
    height: 32px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .tile-icon svg {
    width: 16px;
    height: 16px;
  }

  .tile-copy {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .tile-label {
    font-size: 0.6875rem;
    font-weight: 500;
    color: var(--text-muted);
  }

  .tile-value {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tile-sub {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .checksum-box {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
  }

  .checksum-main {
    min-width: 0;
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .checksum-label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.6875rem;
    font-weight: 500;
    color: var(--text-muted);
  }

  .checksum-label svg {
    width: 13px;
    height: 13px;
    color: var(--tone-success);
    flex-shrink: 0;
  }

  .checksum-value {
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta-badges {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .archive-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding-top: var(--space-2);
    border-top: 1px solid var(--border-subtle);
    font-size: var(--text-xs);
  }

  .archive-label {
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .archive-path {
    min-width: 0;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
