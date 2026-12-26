<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import {
    formatDiffError,
    getDiffDirectory,
    isTauriRuntime,
    queryDiffFiles,
    type DiffViewMode,
  } from "../../api";
  import { isMacPlatform } from "../../shortcuts";
  import { getAppStores } from "../../stores";
  import {
    isErroredFileEntry,
    isHashedFileEntry,
    type DiffDirectoryView,
    type DiffFileEntry,
    type DiffSubdirectoryRow,
    type EntryPresence,
    type FileEntry,
    type FileStatus,
    type FolderStatus,
  } from "../../types";
  import { isAbsoluteDiskPath, joinFullPath } from "../../utils/paths";
  import { FileTypeIcon } from "../explorer";
  import { Badge, Button, Card, CopyButton, RevealInExplorerButton } from "../ui";
  import DiffFileInspector from "./DiffFileInspector.svelte";

  interface Props {
    /** Active backend diff session ID. */
    diffId: number;
    /** Optional root folder display name. */
    rootName?: string | null;
    /** Optional display label for the left ("Before") side in Split-Screen mode. */
    leftLabel?: string | null;
    /** Optional display label for the right ("After") side in Split-Screen mode. */
    rightLabel?: string | null;
    /** Optional absolute root directory path for the left ("Before") side on disk. */
    leftRootPath?: string | null;
    /** Optional absolute root directory path for the right ("After") side on disk. */
    rightRootPath?: string | null;
    /** Optional callback invoked whenever the user switches Unified / Side-by-Side. */
    onViewModeChange?: (mode: DiffViewMode) => void;
    /** Optional callback invoked whenever the file detail inspector sidebar opens or closes. */
    onInspectorOpenChange?: (open: boolean) => void;
    /** Optional callback invoked whenever a file row is selected. */
    onSelectFile?: (entry: DiffFileEntry) => void;
    /** Optional callback to open the unified export dialog with active tree filters. */
    onExport?: (context: {
      statusFilter: FileStatus[];
      query: string | null;
      extension: string | null;
    }) => void;
    /** Optional close callback when rendered inside a modal. */
    onClose?: () => void;
  }

  type RowTone = "added" | "modified" | "removed" | "moved" | "unchanged" | "error";

  type TreeRow =
    | {
        kind: "dir";
        key: string;
        depth: number;
        parentPath: string;
        subdir: DiffSubdirectoryRow;
        expanded: boolean;
        loading: boolean;
        tone: RowTone;
      }
    | {
        kind: "file";
        key: string;
        depth: number;
        parentPath: string;
        file: DiffFileEntry;
        tone: RowTone;
        searchParentDir?: string | null;
      }
    | {
        kind: "loadMore";
        key: string;
        depth: number;
        parentPath: string;
        loaded: number;
        total: number;
        loading: boolean;
      }
    | {
        kind: "loading";
        key: string;
        depth: number;
        parentPath: string;
      }
    | {
        kind: "empty";
        key: string;
        depth: number;
        parentPath: string;
        filtered?: "status" | "unchanged";
      }
    | {
        kind: "error";
        key: string;
        depth: number;
        parentPath: string;
        message: string;
      };

  let {
    diffId,
    rootName = null,
    leftLabel = null,
    rightLabel = null,
    leftRootPath = null,
    rightRootPath = null,
    onViewModeChange,
    onInspectorOpenChange,
    onSelectFile,
    onExport,
    onClose,
  }: Props = $props();

  const { app, i18n, settings, shortcuts, workspace } = getAppStores();

  const isMac = $derived(isMacPlatform(app.info?.platform.os));
  const searchShortcut = $derived(shortcuts.formatForDisplay("action.search", i18n.locale, isMac));
  const normalizedLeftRoot = $derived(isAbsoluteDiskPath(leftRootPath) ? leftRootPath!.trim() : null);
  const normalizedRightRoot = $derived(
    isAbsoluteDiskPath(rightRootPath) ? rightRootPath!.trim() : null,
  );

  function resolveRowRevealRoot(presence: EntryPresence): string | null {
    if (presence === "only_left") {
      return normalizedLeftRoot ?? normalizedRightRoot;
    }
    return normalizedRightRoot ?? normalizedLeftRoot;
  }

  let viewMode = $state<DiffViewMode>(settings.settings?.diff_view_mode ?? "unified");
  let lastSyncedViewMode: DiffViewMode | null = settings.settings?.diff_view_mode ?? null;

  let hideUnchanged = $state<boolean>(settings.settings?.diff_hide_unchanged ?? false);
  let lastSyncedHideUnchanged: boolean | null = settings.settings?.diff_hide_unchanged ?? null;

  $effect(() => {
    const remoteMode = settings.settings?.diff_view_mode;
    if (remoteMode && remoteMode !== lastSyncedViewMode) {
      lastSyncedViewMode = remoteMode;
      viewMode = remoteMode;
    }
  });

  $effect(() => {
    const remoteHideUnchanged = settings.settings?.diff_hide_unchanged;
    if (
      typeof remoteHideUnchanged === "boolean" &&
      remoteHideUnchanged !== lastSyncedHideUnchanged
    ) {
      lastSyncedHideUnchanged = remoteHideUnchanged;
      hideUnchanged = remoteHideUnchanged;
      scrollTop = 0;
      if (viewportEl) {
        viewportEl.scrollTop = 0;
      }
    }
  });

  $effect(() => {
    onViewModeChange?.(viewMode);
  });

  function setViewMode(nextMode: DiffViewMode) {
    if (viewMode === nextMode) {
      return;
    }
    viewMode = nextMode;
    lastSyncedViewMode = nextMode;
    if (isTauriRuntime()) {
      void settings.patch({ diff_view_mode: nextMode });
    }
  }

  const STATUS_FILTER_ORDER: readonly FileStatus[] = [
    "added",
    "modified",
    "removed",
    "error",
    "unchanged",
  ];

  function setHideUnchanged(nextValue: boolean) {
    if (hideUnchanged === nextValue) {
      return;
    }
    hideUnchanged = nextValue;
    lastSyncedHideUnchanged = nextValue;
    let nextStatusFilter = statusFilter;
    if (nextValue && statusFilter.includes("unchanged")) {
      nextStatusFilter = statusFilter.filter((status) => status !== "unchanged");
      statusFilter = nextStatusFilter;
    }
    immediateSearchNext = true;
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    persistTreeState(diffId, { statusFilter: nextStatusFilter, scrollTop: 0 });
    if (isTauriRuntime()) {
      void settings.patch({ diff_hide_unchanged: nextValue });
    }
  }

  function toggleHideUnchanged() {
    setHideUnchanged(!hideUnchanged);
  }

  function toggleStatusFilter(status: FileStatus) {
    const exists = statusFilter.includes(status);
    const nextSet = new Set(statusFilter);
    if (exists) {
      nextSet.delete(status);
    } else {
      nextSet.add(status);
    }
    const next = STATUS_FILTER_ORDER.filter((item) => nextSet.has(item));
    statusFilter = next;
    immediateSearchNext = true;
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    if (!exists && status === "unchanged" && hideUnchanged) {
      hideUnchanged = false;
      lastSyncedHideUnchanged = false;
      if (isTauriRuntime()) {
        void settings.patch({ diff_hide_unchanged: false });
      }
    }
    persistTreeState(diffId, { statusFilter: next, scrollTop: 0 });
  }

  function clearStatusFilter() {
    if (statusFilter.length === 0) {
      return;
    }
    statusFilter = [];
    immediateSearchNext = true;
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    persistTreeState(diffId, { statusFilter: [], scrollTop: 0 });
  }

  function matchesFolderStatusFilter(
    subdir: DiffSubdirectoryRow,
    activeSet: ReadonlySet<FileStatus>,
  ): boolean {
    const fileCounts = subdir.status_summary.files;
    const dirCounts = subdir.status_summary.directories;
    for (const status of activeSet) {
      if (fileCounts[status] > 0) {
        return true;
      }
      if (status === "added" && (subdir.status === "added" || dirCounts.added > 0)) {
        return true;
      }
      if (status === "removed" && (subdir.status === "removed" || dirCounts.removed > 0)) {
        return true;
      }
      if (status === "unchanged" && subdir.status === "unchanged") {
        return true;
      }
    }
    return false;
  }

  const ROW_HEIGHT = 34;
  const OVERSCAN = 14;
  const INDENT_PX = 18;
  const SEARCH_PAGE_SIZE = 500;
  const SEARCH_DEBOUNCE_MS = 140;
  const SCROLL_PERSIST_DEBOUNCE_MS = 150;

  let dirCache = $state.raw<Record<string, DiffDirectoryView>>({});
  let expandedPaths = $state<Set<string>>(new Set());
  let loadingPaths = $state<Set<string>>(new Set());
  let errorPaths = $state<Record<string, string>>({});
  let selectedKey = $state<string | null>(null);
  let inspectorDismissed = $state(false);
  let statusFilter = $state<FileStatus[]>([]);

  let searchInput = $state("");
  let searchInputEl = $state<HTMLInputElement | null>(null);
  let searchItems = $state.raw<DiffFileEntry[]>([]);
  let searchTotal = $state(0);
  let searchHasMore = $state(false);
  let searchLoading = $state(false);
  let searchLoadingMore = $state(false);
  let searchError = $state<string | null>(null);

  let viewportEl = $state<HTMLDivElement | null>(null);
  let scrollTop = $state(0);
  let viewportHeight = $state(440);

  let loadEpoch = 0;
  let searchEpoch = 0;
  let lastSearchedKey: string | null = null;
  let immediateSearchNext = true;
  let loadedDiffId: number | null = null;
  let pendingScrollRestore: number | null = null;

  function persistTreeState(
    targetId: number,
    patch: Partial<{
      dirCache: Record<string, DiffDirectoryView>;
      expandedPaths: string[];
      selectedKey: string | null;
      statusFilter: FileStatus[];
      searchQuery: string;
      scrollTop: number;
    }>,
  ) {
    workspace.updateDiffTreeState(targetId, patch);
  }

  function parseSearchInput(raw: string): { query: string | null; extension: string | null } {
    const trimmed = raw.trim();
    if (!trimmed) {
      return { query: null, extension: null };
    }

    let extension: string | null = null;
    const remainingTokens: string[] = [];

    for (const token of trimmed.split(/\s+/)) {
      const extPrefixMatch = token.match(/^ext:\.?([^\s/\\]+)$/i);
      if (extPrefixMatch && !extension) {
        extension = extPrefixMatch[1].toLowerCase();
        continue;
      }
      const globExtMatch = token.match(/^\*\.([^\s/\\.*]+)$/);
      if (globExtMatch && !extension) {
        extension = globExtMatch[1].toLowerCase();
        continue;
      }
      remainingTokens.push(token);
    }

    const joinedQuery = remainingTokens.join(" ").replace(/\\/g, "/").trim();
    return {
      query: joinedQuery.length > 0 ? joinedQuery : null,
      extension,
    };
  }

  function getParentDirPath(relativePath: string): string | null {
    const idx = relativePath.lastIndexOf("/");
    return idx > 0 ? relativePath.slice(0, idx) : null;
  }

  function splitHighlightSegments(
    text: string,
    needle: string | null,
  ): Array<{ text: string; hit: boolean }> {
    if (!needle || !text) {
      return [{ text, hit: false }];
    }
    const lowerText = text.toLowerCase();
    const lowerNeedle = needle.toLowerCase();
    const needleLen = lowerNeedle.length;
    if (needleLen === 0) {
      return [{ text, hit: false }];
    }

    const segments: Array<{ text: string; hit: boolean }> = [];
    let cursor = 0;
    let matchIdx = lowerText.indexOf(lowerNeedle, cursor);
    if (matchIdx < 0) {
      return [{ text, hit: false }];
    }

    while (matchIdx >= 0) {
      if (matchIdx > cursor) {
        segments.push({ text: text.slice(cursor, matchIdx), hit: false });
      }
      segments.push({ text: text.slice(matchIdx, matchIdx + needleLen), hit: true });
      cursor = matchIdx + needleLen;
      matchIdx = lowerText.indexOf(lowerNeedle, cursor);
    }

    if (cursor < text.length) {
      segments.push({ text: text.slice(cursor), hit: false });
    }
    return segments;
  }

  function handleSearchInput(event: Event) {
    const nextValue = (event.currentTarget as HTMLInputElement).value;
    searchInput = nextValue;
    immediateSearchNext = false;
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    persistTreeState(diffId, { searchQuery: nextValue, scrollTop: 0 });
  }

  function clearSearch() {
    if (!searchInput) {
      return;
    }
    searchInput = "";
    immediateSearchNext = true;
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    persistTreeState(diffId, { searchQuery: "", scrollTop: 0 });
    searchInputEl?.focus();
  }

  function clearAllFilters() {
    searchInput = "";
    statusFilter = [];
    immediateSearchNext = true;
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    persistTreeState(diffId, { searchQuery: "", statusFilter: [], scrollTop: 0 });
  }

  function handleSearchKeydown(event: KeyboardEvent) {
    if (event.key === "ArrowDown" && visibleRows.length > 0) {
      event.preventDefault();
      viewportEl?.focus();
      selectRow(visibleRows[0]);
      ensureRowVisible(0);
    }
  }

  async function runSearchQuery(params: {
    diffId: number;
    query: string | null;
    extension: string | null;
    statusFilter: FileStatus[] | null;
    changesOnly: boolean;
    epoch: number;
    filterKey: string;
  }) {
    searchLoading = true;
    searchLoadingMore = false;
    searchError = null;
    try {
      const response = await queryDiffFiles({
        diff_id: params.diffId,
        status_filter: params.statusFilter,
        changes_only: params.changesOnly,
        query: params.query,
        extension: params.extension,
        offset: 0,
        limit: SEARCH_PAGE_SIZE,
      });
      if (params.epoch !== searchEpoch || params.diffId !== diffId) {
        return;
      }
      lastSearchedKey = params.filterKey;
      searchItems = response.items;
      searchTotal = response.total_matched;
      searchHasMore = response.has_more;
    } catch (err) {
      if (params.epoch !== searchEpoch || params.diffId !== diffId) {
        return;
      }
      searchError = formatDiffError(err);
    } finally {
      if (params.epoch === searchEpoch && params.diffId === diffId) {
        searchLoading = false;
      }
    }
  }

  async function loadMoreSearchResults() {
    if (searchLoading || searchLoadingMore || !searchHasMore || !isSearchActive || !isTauriRuntime()) {
      return;
    }
    const epoch = searchEpoch;
    const targetDiffId = diffId;
    const activeStatuses = [...statusFilter];
    const changesOnly = activeStatuses.length === 0 && hideUnchanged;
    searchLoadingMore = true;
    searchError = null;
    try {
      const response = await queryDiffFiles({
        diff_id: targetDiffId,
        status_filter: activeStatuses.length > 0 ? activeStatuses : null,
        changes_only: changesOnly,
        query: parsedSearch.query,
        extension: parsedSearch.extension,
        offset: searchItems.length,
        limit: SEARCH_PAGE_SIZE,
      });
      if (epoch !== searchEpoch || targetDiffId !== diffId) {
        return;
      }
      searchItems = [...searchItems, ...response.items];
      searchTotal = response.total_matched;
      searchHasMore = response.has_more;
    } catch (err) {
      if (epoch !== searchEpoch || targetDiffId !== diffId) {
        return;
      }
      searchError = formatDiffError(err);
    } finally {
      if (epoch === searchEpoch && targetDiffId === diffId) {
        searchLoadingMore = false;
      }
    }
  }

  function retrySearchQuery() {
    if (!isSearchActive || !isTauriRuntime()) {
      return;
    }
    const activeStatuses = [...statusFilter];
    const changesOnly = activeStatuses.length === 0 && hideUnchanged;
    const filterKey = JSON.stringify({
      id: diffId,
      query: parsedSearch.query,
      extension: parsedSearch.extension,
      activeStatuses,
      changesOnly,
    });
    lastSearchedKey = null;
    const epoch = ++searchEpoch;
    void runSearchQuery({
      diffId,
      query: parsedSearch.query,
      extension: parsedSearch.extension,
      statusFilter: activeStatuses.length > 0 ? activeStatuses : null,
      changesOnly,
      epoch,
      filterKey,
    });
  }

  // Hydrate persisted tree state (or fetch root once) whenever the active diff ID changes.
  $effect(() => {
    const id = diffId;
    if (id === loadedDiffId) {
      return;
    }
    loadedDiffId = id;
    untrack(() => {
      loadEpoch += 1;
      searchEpoch += 1;
      lastSearchedKey = null;
      immediateSearchNext = true;
      loadingPaths = new Set();
      errorPaths = {};
      searchItems = [];
      searchTotal = 0;
      searchHasMore = false;
      searchLoading = false;
      searchLoadingMore = false;
      searchError = null;

      const saved = workspace.diffTreeStates[id];
      inspectorDismissed = false;
      if (saved) {
        dirCache = saved.dirCache;
        expandedPaths = new Set(saved.expandedPaths);
        selectedKey = saved.selectedKey;
        statusFilter = saved.statusFilter ? [...saved.statusFilter] : [];
        searchInput = saved.searchQuery ?? "";
        scrollTop = saved.scrollTop;
        pendingScrollRestore = saved.scrollTop;
      } else {
        dirCache = {};
        expandedPaths = new Set();
        selectedKey = null;
        statusFilter = [];
        searchInput = "";
        scrollTop = 0;
        pendingScrollRestore = 0;
      }

      if (viewportEl && pendingScrollRestore !== null) {
        viewportEl.scrollTop = pendingScrollRestore;
        pendingScrollRestore = null;
      }

      if (!saved?.dirCache[""] && isTauriRuntime()) {
        void fetchDirectory(id, "", loadEpoch);
      }
    });
  });

  // Restore saved scrollTop once the virtualized viewport element mounts.
  $effect(() => {
    const el = viewportEl;
    if (el && pendingScrollRestore !== null) {
      el.scrollTop = pendingScrollRestore;
      pendingScrollRestore = null;
    }
  });

  async function fetchDirectory(targetDiffId: number, relativePath: string, epoch: number) {
    if (loadingPaths.has(relativePath)) {
      return;
    }

    const nextLoading = new Set(loadingPaths);
    nextLoading.add(relativePath);
    loadingPaths = nextLoading;

    if (errorPaths[relativePath]) {
      const nextErrors = { ...errorPaths };
      delete nextErrors[relativePath];
      errorPaths = nextErrors;
    }

    try {
      const view = await getDiffDirectory({
        diff_id: targetDiffId,
        relative_path: relativePath,
      });
      if (epoch !== loadEpoch || targetDiffId !== diffId) {
        return;
      }
      const nextCache = { ...dirCache, [relativePath]: view };
      dirCache = nextCache;
      persistTreeState(targetDiffId, { dirCache: nextCache });
    } catch (err) {
      if (epoch !== loadEpoch || targetDiffId !== diffId) {
        return;
      }
      errorPaths = { ...errorPaths, [relativePath]: formatDiffError(err) };
    } finally {
      if (epoch === loadEpoch && targetDiffId === diffId) {
        const after = new Set(loadingPaths);
        after.delete(relativePath);
        loadingPaths = after;
      }
    }
  }

  function toggleDirectory(relativePath: string) {
    const next = new Set(expandedPaths);
    if (next.has(relativePath)) {
      next.delete(relativePath);
      expandedPaths = next;
      persistTreeState(diffId, { expandedPaths: Array.from(next) });
      return;
    }

    next.add(relativePath);
    expandedPaths = next;
    persistTreeState(diffId, { expandedPaths: Array.from(next) });

    if (!dirCache[relativePath] && isTauriRuntime()) {
      void fetchDirectory(diffId, relativePath, loadEpoch);
    }
  }

  function collapseAll() {
    if (expandedPaths.size === 0) {
      return;
    }
    expandedPaths = new Set();
    scrollTop = 0;
    if (viewportEl) {
      viewportEl.scrollTop = 0;
    }
    persistTreeState(diffId, { expandedPaths: [], scrollTop: 0 });
  }

  function selectRow(row: TreeRow) {
    selectedKey = row.key;
    persistTreeState(diffId, { selectedKey: row.key });
    if (row.kind === "file") {
      inspectorDismissed = false;
      onSelectFile?.(row.file);
    }
  }

  function statusToTone(status: FileStatus | FolderStatus): RowTone {
    switch (status) {
      case "added":
        return "added";
      case "modified":
        return "modified";
      case "removed":
        return "removed";
      case "error":
        return "error";
      default:
        return "unchanged";
    }
  }

  function toneToIconTone(tone: RowTone): "default" | "success" | "warning" | "danger" | "info" | "muted" {
    switch (tone) {
      case "added":
        return "success";
      case "modified":
        return "warning";
      case "removed":
      case "error":
        return "danger";
      case "moved":
        return "info";
      case "unchanged":
        return "muted";
    }
  }

  function toneLabel(tone: RowTone): string {
    switch (tone) {
      case "added":
        return i18n.t("diff.summary.added");
      case "modified":
        return i18n.t("diff.summary.modified");
      case "removed":
        return i18n.t("diff.summary.removed");
      case "moved":
        return i18n.t("diff.summary.moved");
      case "error":
        return i18n.t("diff.summary.error");
      case "unchanged":
        return i18n.t("diff.summary.unchanged");
    }
  }

  function formatShortHash(hash: string): string {
    if (hash.length <= 16) {
      return hash;
    }
    return `${hash.slice(0, 8)}…${hash.slice(-6)}`;
  }

  function getEntrySize(entry: FileEntry | null | undefined): number | null {
    return entry?.size ?? null;
  }

  function formatFileSizeSummary(file: DiffFileEntry): string | null {
    const leftSize = getEntrySize(file.left);
    const rightSize = getEntrySize(file.right);
    if (file.status === "modified" && leftSize !== null && rightSize !== null && leftSize !== rightSize) {
      const delta = rightSize - leftSize;
      const sign = delta > 0 ? "+" : "−";
      return `${i18n.formatBytes(rightSize)} (${sign}${i18n.formatBytes(Math.abs(delta))})`;
    }
    const primary = rightSize ?? leftSize;
    return primary !== null ? i18n.formatBytes(primary) : null;
  }

  const rootView = $derived(dirCache[""] ?? null);
  const rootLoading = $derived(loadingPaths.has(""));
  const rootError = $derived(errorPaths[""] ?? null);
  const hasRootEntries = $derived(
    Boolean(rootView && (rootView.files.length > 0 || rootView.sub_directories.length > 0)),
  );
  const rootFileCounts = $derived(
    rootView?.status_summary.files ?? {
      unchanged: 0,
      modified: 0,
      added: 0,
      removed: 0,
      error: 0,
    },
  );
  const unchangedFileCount = $derived(rootFileCounts.unchanged);
  const statusFilterSet = $derived(new Set<FileStatus>(statusFilter));
  const hasStatusFilter = $derived(statusFilter.length > 0);
  const parsedSearch = $derived(parseSearchInput(searchInput));
  const isSearchActive = $derived(Boolean(parsedSearch.query || parsedSearch.extension));
  const highlightNeedle = $derived(
    parsedSearch.query ?? (parsedSearch.extension ? `.${parsedSearch.extension}` : null),
  );

  // Run debounced real-time backend search whenever search input or active filters change.
  $effect(() => {
    const id = diffId;
    const query = parsedSearch.query;
    const extension = parsedSearch.extension;
    const activeStatuses = [...statusFilter];
    const changesOnly = activeStatuses.length === 0 && hideUnchanged;

    if (!query && !extension) {
      untrack(() => {
        searchEpoch += 1;
        lastSearchedKey = null;
        searchItems = [];
        searchTotal = 0;
        searchHasMore = false;
        searchLoading = false;
        searchLoadingMore = false;
        searchError = null;
      });
      return;
    }

    if (!isTauriRuntime()) {
      return;
    }

    const filterKey = JSON.stringify({
      id,
      query,
      extension,
      activeStatuses,
      changesOnly,
    });
    if (filterKey === lastSearchedKey) {
      return;
    }

    const epoch = ++searchEpoch;
    const delay = immediateSearchNext ? 0 : SEARCH_DEBOUNCE_MS;
    immediateSearchNext = false;

    const timer = setTimeout(() => {
      void runSearchQuery({
        diffId: id,
        query,
        extension,
        statusFilter: activeStatuses.length > 0 ? activeStatuses : null,
        changesOnly,
        epoch,
        filterKey,
      });
    }, delay);

    return () => {
      clearTimeout(timer);
    };
  });

  onMount(() => {
    const unbindSearch = shortcuts.bind("action.search", () => {
      if (searchInputEl) {
        searchInputEl.focus();
        searchInputEl.select();
        return true;
      }
      return false;
    });
    const unbindCancel = shortcuts.bind("action.cancel", () => {
      if (searchInput.trim().length > 0) {
        clearSearch();
        return true;
      }
      if (inspectorOpen) {
        inspectorDismissed = true;
        return true;
      }
      return false;
    });
    return () => {
      unbindSearch();
      unbindCancel();
    };
  });

  const visibleRows = $derived.by<TreeRow[]>(() => {
    if (isSearchActive) {
      const rows: TreeRow[] = searchItems.map((file) => ({
        kind: "file",
        key: `file:${file.relative_path}`,
        depth: 0,
        parentPath: "",
        file,
        tone: statusToTone(file.status),
        searchParentDir: getParentDirPath(file.relative_path),
      }));
      if (searchHasMore) {
        rows.push({
          kind: "loadMore",
          key: "search:load-more",
          depth: 0,
          parentPath: "",
          loaded: searchItems.length,
          total: searchTotal,
          loading: searchLoadingMore,
        });
      }
      return rows;
    }

    const root = dirCache[""];
    if (!root) {
      return [];
    }

    const activeStatuses = statusFilterSet;
    const filterByStatus = activeStatuses.size > 0;
    const rows: TreeRow[] = [];

    const appendChildren = (view: DiffDirectoryView, depth: number) => {
      for (const subdir of view.sub_directories) {
        if (filterByStatus) {
          if (!matchesFolderStatusFilter(subdir, activeStatuses)) {
            continue;
          }
        } else if (hideUnchanged && subdir.status === "unchanged") {
          continue;
        }
        const isExpanded = expandedPaths.has(subdir.relative_path);
        const isLoading = loadingPaths.has(subdir.relative_path);

        rows.push({
          kind: "dir",
          key: `dir:${subdir.relative_path}`,
          depth,
          parentPath: view.relative_path,
          subdir,
          expanded: isExpanded,
          loading: isLoading,
          tone: statusToTone(subdir.status),
        });

        if (isExpanded) {
          const childView = dirCache[subdir.relative_path];
          const childError = errorPaths[subdir.relative_path];
          if (childView) {
            const beforeLen = rows.length;
            appendChildren(childView, depth + 1);
            if (rows.length === beforeLen) {
              const hasHiddenChildren =
                childView.files.length > 0 || childView.sub_directories.length > 0;
              const filtered: "status" | "unchanged" | undefined = hasHiddenChildren
                ? filterByStatus
                  ? "status"
                  : hideUnchanged
                    ? "unchanged"
                    : undefined
                : undefined;
              rows.push({
                kind: "empty",
                key: `empty:${subdir.relative_path}`,
                depth: depth + 1,
                parentPath: subdir.relative_path,
                filtered,
              });
            }
          } else if (childError) {
            rows.push({
              kind: "error",
              key: `err:${subdir.relative_path}`,
              depth: depth + 1,
              parentPath: subdir.relative_path,
              message: childError,
            });
          } else {
            rows.push({
              kind: "loading",
              key: `load:${subdir.relative_path}`,
              depth: depth + 1,
              parentPath: subdir.relative_path,
            });
          }
        }
      }

      for (const file of view.files) {
        if (filterByStatus) {
          if (!activeStatuses.has(file.status)) {
            continue;
          }
        } else if (hideUnchanged && file.status === "unchanged") {
          continue;
        }
        rows.push({
          kind: "file",
          key: `file:${file.relative_path}`,
          depth,
          parentPath: view.relative_path,
          file,
          tone: statusToTone(file.status),
        });
      }
    };

    appendChildren(root, 0);
    return rows;
  });

  const totalHeight = $derived(visibleRows.length * ROW_HEIGHT);
  const startIndex = $derived(Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - OVERSCAN));
  const endIndex = $derived(
    Math.min(
      visibleRows.length,
      Math.ceil((scrollTop + Math.max(viewportHeight, ROW_HEIGHT)) / ROW_HEIGHT) + OVERSCAN,
    ),
  );
  const offsetY = $derived(startIndex * ROW_HEIGHT);
  const windowedRows = $derived(visibleRows.slice(startIndex, endIndex));

  // Keep virtual scrollTop within bounds whenever filtering shrinks the visible row list.
  $effect(() => {
    const maxScroll = Math.max(0, totalHeight - viewportHeight);
    if (scrollTop > maxScroll) {
      scrollTop = maxScroll;
      if (viewportEl) {
        viewportEl.scrollTop = maxScroll;
      }
    }
  });

  const selectedRow = $derived<TreeRow | null>(
    selectedKey ? (visibleRows.find((row) => row.key === selectedKey) ?? null) : null,
  );

  const selectedFileEntry = $derived<DiffFileEntry | null>(
    selectedRow?.kind === "file" ? selectedRow.file : null,
  );

  const inspectorOpen = $derived(Boolean(selectedFileEntry && !inspectorDismissed));

  $effect(() => {
    onInspectorOpenChange?.(inspectorOpen);
  });

  const resolvedTitle = $derived(
    rootView?.name?.trim() || rootName?.trim() || i18n.t("diff.tree.title"),
  );

  const resolvedSubtitle = $derived.by(() => {
    if (isSearchActive) {
      if (searchLoading && searchItems.length === 0) {
        return i18n.t("diff.tree.searching");
      }
      if (searchHasMore) {
        return i18n.t("diff.tree.searchSubtitlePartial", {
          shown: i18n.formatNumber(searchItems.length),
          total: i18n.formatNumber(searchTotal),
        });
      }
      return i18n.t("diff.tree.searchSubtitle", {
        count: i18n.formatNumber(searchTotal),
      });
    }
    return i18n.t("diff.tree.subtitle", {
      rows: i18n.formatNumber(visibleRows.length),
      expanded: i18n.formatNumber(expandedPaths.size),
    });
  });

  let scrollPersistTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingScrollPersist: { id: number; scrollTop: number } | null = null;

  function flushScrollPersist() {
    if (scrollPersistTimer !== null) {
      clearTimeout(scrollPersistTimer);
      scrollPersistTimer = null;
    }
    if (pendingScrollPersist !== null) {
      const { id, scrollTop: top } = pendingScrollPersist;
      pendingScrollPersist = null;
      if (workspace.loadedDiffs.some((d) => d.diff_id === id)) {
        persistTreeState(id, { scrollTop: top });
      }
    }
  }

  function scheduleScrollPersist(targetId: number, top: number) {
    if (pendingScrollPersist !== null && pendingScrollPersist.id !== targetId) {
      flushScrollPersist();
    }
    pendingScrollPersist = { id: targetId, scrollTop: top };
    if (scrollPersistTimer !== null) {
      clearTimeout(scrollPersistTimer);
    }
    scrollPersistTimer = setTimeout(() => {
      flushScrollPersist();
    }, SCROLL_PERSIST_DEBOUNCE_MS);
  }

  onDestroy(() => {
    flushScrollPersist();
  });

  function handleScroll(event: Event) {
    const nextScrollTop = (event.currentTarget as HTMLDivElement).scrollTop;
    scrollTop = nextScrollTop;
    scheduleScrollPersist(diffId, nextScrollTop);
  }

  function ensureRowVisible(index: number) {
    if (!viewportEl) {
      return;
    }
    const rowTop = index * ROW_HEIGHT;
    const rowBottom = rowTop + ROW_HEIGHT;
    if (rowTop < viewportEl.scrollTop) {
      viewportEl.scrollTop = rowTop;
      scrollTop = rowTop;
    } else if (rowBottom > viewportEl.scrollTop + viewportEl.clientHeight) {
      const nextTop = Math.max(0, rowBottom - viewportEl.clientHeight);
      viewportEl.scrollTop = nextTop;
      scrollTop = nextTop;
    }
  }

  function handleTreeKeydown(event: KeyboardEvent) {
    if (visibleRows.length === 0) {
      return;
    }

    const currentIdx = selectedKey ? visibleRows.findIndex((row) => row.key === selectedKey) : -1;

    if (event.key === "ArrowDown") {
      event.preventDefault();
      const nextIdx = currentIdx < 0 ? 0 : Math.min(visibleRows.length - 1, currentIdx + 1);
      selectRow(visibleRows[nextIdx]);
      ensureRowVisible(nextIdx);
      return;
    }

    if (event.key === "ArrowUp") {
      event.preventDefault();
      const nextIdx = currentIdx < 0 ? visibleRows.length - 1 : Math.max(0, currentIdx - 1);
      selectRow(visibleRows[nextIdx]);
      ensureRowVisible(nextIdx);
      return;
    }

    if (event.key === "Home") {
      event.preventDefault();
      selectRow(visibleRows[0]);
      ensureRowVisible(0);
      return;
    }

    if (event.key === "End") {
      event.preventDefault();
      const last = visibleRows.length - 1;
      selectRow(visibleRows[last]);
      ensureRowVisible(last);
      return;
    }

    if (currentIdx < 0) {
      return;
    }
    const current = visibleRows[currentIdx];

    if (event.key === "ArrowRight") {
      event.preventDefault();
      if (current.kind === "dir") {
        if (!current.expanded) {
          toggleDirectory(current.subdir.relative_path);
        } else if (currentIdx + 1 < visibleRows.length && visibleRows[currentIdx + 1].depth > current.depth) {
          selectRow(visibleRows[currentIdx + 1]);
          ensureRowVisible(currentIdx + 1);
        }
      }
      return;
    }

    if (event.key === "ArrowLeft") {
      event.preventDefault();
      if (current.kind === "dir" && current.expanded) {
        toggleDirectory(current.subdir.relative_path);
      } else if (current.parentPath) {
        const parentKey = `dir:${current.parentPath}`;
        const parentIdx = visibleRows.findIndex((row) => row.key === parentKey);
        if (parentIdx >= 0) {
          selectRow(visibleRows[parentIdx]);
          ensureRowVisible(parentIdx);
        }
      }
      return;
    }

    if (event.key === "Enter" || event.key === " ") {
      if (current.kind === "dir") {
        event.preventDefault();
        toggleDirectory(current.subdir.relative_path);
      } else if (current.kind === "loadMore") {
        event.preventDefault();
        void loadMoreSearchResults();
      }
    }
  }
</script>

{#snippet highlightedText(text: string)}
  {#each splitHighlightSegments(text, highlightNeedle) as seg}
    {#if seg.hit}<mark class="search-hit">{seg.text}</mark>{:else}{seg.text}{/if}
  {/each}
{/snippet}

<Card title={resolvedTitle} subtitle={resolvedSubtitle}>
  {#snippet actions()}
    <div class="header-actions">
      <div class="view-switch" role="tablist" aria-label={i18n.t("diff.tree.viewModeAria")}>
        <button
          type="button"
          role="tab"
          class="view-switch-btn"
          class:is-active={viewMode === "unified"}
          aria-selected={viewMode === "unified"}
          onclick={() => setViewMode("unified")}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <line x1="7" x2="17" y1="9" y2="9" />
            <line x1="7" x2="17" y1="13" y2="13" />
            <line x1="7" x2="13" y1="17" y2="17" />
          </svg>
          <span>{i18n.t("diff.tree.viewUnified")}</span>
        </button>
        <button
          type="button"
          role="tab"
          class="view-switch-btn"
          class:is-active={viewMode === "side_by_side"}
          aria-selected={viewMode === "side_by_side"}
          onclick={() => setViewMode("side_by_side")}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <line x1="12" x2="12" y1="4" y2="20" />
          </svg>
          <span>{i18n.t("diff.tree.viewSideBySide")}</span>
        </button>
      </div>

      {#if selectedFileEntry && inspectorDismissed}
        <Button variant="secondary" size="sm" onclick={() => (inspectorDismissed = false)}>
          {i18n.t("diff.tree.openInspector")}
        </Button>
      {/if}

      {#if expandedPaths.size > 0 && !isSearchActive}
        <Button variant="ghost" size="sm" onclick={collapseAll}>
          {i18n.t("diff.tree.collapseAll")}
        </Button>
      {/if}

      {#if onExport}
        <Button
          variant="secondary"
          size="sm"
          title={i18n.t("diff.exportChooser.triggerTitle")}
          onclick={() =>
            onExport({
              statusFilter: [...statusFilter],
              query: parsedSearch.query,
              extension: parsedSearch.extension,
            })}
        >
          <svg
            class="export-btn-icon"
            viewBox="0 0 24 24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.9"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
            <polyline points="7 10 12 15 17 10" />
            <line x1="12" x2="12" y1="15" y2="3" />
          </svg>
          <span>{i18n.t("diff.exportChooser.triggerLabel")}</span>
        </Button>
      {/if}

      {#if onClose}
        <Button variant="ghost" size="sm" onclick={onClose}>
          {i18n.t("common.close")}
        </Button>
      {/if}
    </div>
  {/snippet}

  {#if !isTauriRuntime()}
    <div class="tree-notice" role="note">
      <p>{i18n.t("diff.tree.previewNotice")}</p>
    </div>
  {:else if rootLoading && !rootView}
    <div class="tree-notice">
      <span class="mini-spinner" aria-hidden="true"></span>
      <span>{i18n.t("diff.tree.loadingRoot")}</span>
    </div>
  {:else if rootError && !rootView}
    <div class="tree-notice is-error" role="alert">
      <span>{rootError}</span>
      <Button
        variant="secondary"
        size="sm"
        onclick={() => void fetchDirectory(diffId, "", loadEpoch)}
      >
        {i18n.t("diff.tree.retry")}
      </Button>
    </div>
  {:else}
    <div class="search-bar" class:is-active={isSearchActive}>
      <svg
        class="search-icon"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        stroke-width="2"
        stroke-linecap="round"
        stroke-linejoin="round"
        aria-hidden="true"
      >
        <circle cx="11" cy="11" r="7" />
        <line x1="21" x2="16.65" y1="21" y2="16.65" />
      </svg>

      <input
        bind:this={searchInputEl}
        type="search"
        class="search-input"
        value={searchInput}
        placeholder={i18n.t("diff.tree.searchPlaceholder")}
        aria-label={i18n.t("diff.tree.searchAria")}
        autocomplete="off"
        spellcheck="false"
        oninput={handleSearchInput}
        onkeydown={handleSearchKeydown}
      />

      <div class="search-accessories">
        {#if parsedSearch.extension}
          <span
            class="search-ext-badge mono"
            title={i18n.t("diff.tree.searchExtBadgeHint", { ext: `.${parsedSearch.extension}` })}
          >
            .{parsedSearch.extension}
          </span>
        {/if}

        {#if searchLoading}
          <span class="mini-spinner" aria-hidden="true"></span>
        {:else if isSearchActive}
          <span class="search-count mono" aria-live="polite">
            {i18n.t("diff.tree.searchMatchBadge", {
              count: i18n.formatNumber(searchTotal),
            })}
          </span>
        {:else if searchShortcut}
          <kbd class="search-kbd mono" aria-hidden="true">{searchShortcut}</kbd>
        {/if}

        {#if searchInput.length > 0}
          <button
            type="button"
            class="search-clear-btn"
            title={i18n.t("diff.tree.clearSearch")}
            aria-label={i18n.t("diff.tree.clearSearch")}
            onclick={clearSearch}
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <line x1="18" x2="6" y1="6" y2="18" />
              <line x1="6" x2="18" y1="6" y2="18" />
            </svg>
          </button>
        {/if}
      </div>
    </div>

    <div class="tree-toolbar">
      <div
        class="status-filters"
        class:has-active={hasStatusFilter}
        role="group"
        aria-label={i18n.t("diff.tree.statusFilterAria")}
      >
        <button
          type="button"
          class="status-chip tone-added"
          class:is-active={statusFilterSet.has("added")}
          class:is-zero={rootFileCounts.added === 0}
          aria-pressed={statusFilterSet.has("added")}
          title={i18n.t("diff.tree.filterStatusHint", { status: i18n.t("diff.summary.added") })}
          onclick={() => toggleStatusFilter("added")}
        >
          <span class="chip-symbol mono" aria-hidden="true">+</span>
          <span>{i18n.t("diff.summary.added")}</span>
          <span class="chip-count mono">{i18n.formatNumber(rootFileCounts.added)}</span>
        </button>

        <button
          type="button"
          class="status-chip tone-modified"
          class:is-active={statusFilterSet.has("modified")}
          class:is-zero={rootFileCounts.modified === 0}
          aria-pressed={statusFilterSet.has("modified")}
          title={i18n.t("diff.tree.filterStatusHint", { status: i18n.t("diff.summary.modified") })}
          onclick={() => toggleStatusFilter("modified")}
        >
          <span class="chip-symbol mono" aria-hidden="true">~</span>
          <span>{i18n.t("diff.summary.modified")}</span>
          <span class="chip-count mono">{i18n.formatNumber(rootFileCounts.modified)}</span>
        </button>

        <button
          type="button"
          class="status-chip tone-removed"
          class:is-active={statusFilterSet.has("removed")}
          class:is-zero={rootFileCounts.removed === 0}
          aria-pressed={statusFilterSet.has("removed")}
          title={i18n.t("diff.tree.filterStatusHint", { status: i18n.t("diff.summary.removed") })}
          onclick={() => toggleStatusFilter("removed")}
        >
          <span class="chip-symbol mono" aria-hidden="true">−</span>
          <span>{i18n.t("diff.summary.removed")}</span>
          <span class="chip-count mono">{i18n.formatNumber(rootFileCounts.removed)}</span>
        </button>

        {#if rootFileCounts.error > 0 || statusFilterSet.has("error")}
          <button
            type="button"
            class="status-chip tone-error"
            class:is-active={statusFilterSet.has("error")}
            class:is-zero={rootFileCounts.error === 0}
            aria-pressed={statusFilterSet.has("error")}
            title={i18n.t("diff.tree.filterStatusHint", { status: i18n.t("diff.summary.error") })}
            onclick={() => toggleStatusFilter("error")}
          >
            <span class="chip-symbol mono" aria-hidden="true">!</span>
            <span>{i18n.t("diff.summary.error")}</span>
            <span class="chip-count mono">{i18n.formatNumber(rootFileCounts.error)}</span>
          </button>
        {/if}

        {#if statusFilterSet.has("unchanged")}
          <button
            type="button"
            class="status-chip tone-unchanged is-active"
            aria-pressed="true"
            title={i18n.t("diff.tree.filterStatusHint", { status: i18n.t("diff.summary.unchanged") })}
            onclick={() => toggleStatusFilter("unchanged")}
          >
            <span class="chip-symbol mono" aria-hidden="true">=</span>
            <span>{i18n.t("diff.summary.unchanged")}</span>
            <span class="chip-count mono">{i18n.formatNumber(rootFileCounts.unchanged)}</span>
          </button>
        {/if}

        {#if hasStatusFilter}
          <button
            type="button"
            class="status-reset-btn"
            onclick={clearStatusFilter}
          >
            {i18n.t("diff.tree.clearStatusFilter")}
          </button>
        {/if}
      </div>

      <button
        type="button"
        role="switch"
        aria-checked={hideUnchanged}
        class="quick-filter-toggle"
        class:is-active={hideUnchanged}
        title={hideUnchanged
          ? i18n.t("diff.tree.showUnchangedHint")
          : i18n.t("diff.tree.hideUnchangedHint")}
        onclick={toggleHideUnchanged}
      >
        <span class="switch-track" aria-hidden="true">
          <span class="switch-thumb"></span>
        </span>
        <span class="switch-label">{i18n.t("diff.tree.hideUnchanged")}</span>
        {#if unchangedFileCount > 0}
          <span class="switch-count mono">
            {i18n.formatNumber(unchangedFileCount)}
          </span>
        {/if}
      </button>
    </div>

    {#if isSearchActive && searchError}
      <div class="tree-notice is-error" role="alert">
        <span>{searchError}</span>
        <Button variant="secondary" size="sm" onclick={retrySearchQuery}>
          {i18n.t("diff.tree.retry")}
        </Button>
      </div>
    {:else if isSearchActive && searchLoading && searchItems.length === 0}
      <div class="tree-notice">
        <span class="mini-spinner" aria-hidden="true"></span>
        <span>{i18n.t("diff.tree.searching")}</span>
      </div>
    {:else if visibleRows.length === 0}
      {#if isSearchActive}
        <div class="tree-empty-filtered" role="status">
          <p class="tree-empty-filtered-text">
            {i18n.t("diff.tree.searchEmpty", { query: searchInput.trim() })}
          </p>
          <div class="empty-actions">
            <Button variant="secondary" size="sm" onclick={clearSearch}>
              {i18n.t("diff.tree.clearSearch")}
            </Button>
            {#if hasStatusFilter}
              <Button variant="ghost" size="sm" onclick={clearAllFilters}>
                {i18n.t("diff.tree.clearAllFilters")}
              </Button>
            {/if}
          </div>
        </div>
      {:else if hasStatusFilter && hasRootEntries}
        <div class="tree-empty-filtered" role="status">
          <p class="tree-empty-filtered-text">
            {i18n.t("diff.tree.statusFilteredEmptyRoot")}
          </p>
          <Button variant="secondary" size="sm" onclick={clearStatusFilter}>
            {i18n.t("diff.tree.clearStatusFilter")}
          </Button>
        </div>
      {:else if hideUnchanged && hasRootEntries}
        <div class="tree-empty-filtered" role="status">
          <p class="tree-empty-filtered-text">
            {unchangedFileCount > 0
              ? i18n.t("diff.tree.filteredEmptyRoot", {
                  count: i18n.formatNumber(unchangedFileCount),
                })
              : i18n.t("diff.tree.filteredEmptyRootGeneric")}
          </p>
          <Button variant="secondary" size="sm" onclick={() => setHideUnchanged(false)}>
            {i18n.t("diff.tree.showUnchangedAction")}
          </Button>
        </div>
      {:else}
        <p class="tree-status-note">{i18n.t("diff.tree.emptyRoot")}</p>
      {/if}
    {:else}
    <div class="tree-workspace" class:has-inspector={inspectorOpen} class:is-split={viewMode === "side_by_side"}>
      <div class="tree-main">
    {#if viewMode === "side_by_side"}
      <div class="split-header">
        <div class="split-col-head">
          <span class="split-dot is-before" aria-hidden="true"></span>
          <span class="split-col-role">{i18n.t("diff.tree.splitLeftHeader")}</span>
          {#if leftLabel}
            <span class="split-col-name" title={leftLabel}>{leftLabel}</span>
          {/if}
        </div>
        <div class="split-col-head is-right">
          <span class="split-dot is-after" aria-hidden="true"></span>
          <span class="split-col-role">{i18n.t("diff.tree.splitRightHeader")}</span>
          {#if rightLabel}
            <span class="split-col-name" title={rightLabel}>{rightLabel}</span>
          {/if}
        </div>
      </div>
    {/if}

    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <div
      bind:this={viewportEl}
      bind:clientHeight={viewportHeight}
      class="tree-viewport"
      class:is-split={viewMode === "side_by_side"}
      role="tree"
      tabindex="0"
      aria-label={i18n.t("diff.tree.ariaLabel")}
      onscroll={handleScroll}
      onkeydown={handleTreeKeydown}
    >
      <div class="tree-spacer" style:height="{totalHeight}px">
        <div class="tree-window" style:transform="translateY({offsetY}px)">
          {#each windowedRows as row (row.key)}
            {@const isSelected = selectedKey === row.key}
            {#if viewMode === "side_by_side"}
              {#if row.kind === "dir"}
                {@const dirFiles = row.subdir.status_summary.files}
                {@const showLeft = row.subdir.presence !== "only_right"}
                {@const showRight = row.subdir.presence !== "only_left"}
                {@const leftDirName = row.subdir.left_name ?? row.subdir.name}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <div
                  role="treeitem"
                  tabindex="-1"
                  aria-expanded={row.expanded}
                  aria-level={row.depth + 1}
                  aria-selected={isSelected}
                  class="tree-row is-split-row is-dir status-{row.tone}"
                  class:is-selected={isSelected}
                  style:height="{ROW_HEIGHT}px"
                  onclick={() => {
                    selectRow(row);
                    toggleDirectory(row.subdir.relative_path);
                  }}
                >
                  <span
                    class="split-pane pane-left"
                    class:is-empty={!showLeft}
                    class:pane-removed={row.subdir.presence === "only_left"}
                    class:pane-modified={row.tone === "modified" && showLeft}
                    style:padding-left="{10 + row.depth * INDENT_PX}px"
                  >
                    {#if showLeft}
                      <span class="chevron" class:is-open={row.expanded} aria-hidden="true">
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
                          <polyline points="9 18 15 12 9 6" />
                        </svg>
                      </span>
                      <FileTypeIcon
                        kind="folder"
                        name={leftDirName}
                        expanded={row.expanded}
                        tone={toneToIconTone(row.tone)}
                      />
                      <span
                        class="row-name"
                        class:is-removed={row.tone === "removed"}
                        title={row.subdir.relative_path}
                      >
                        {leftDirName}
                      </span>
                    {:else}
                      <span class="split-empty-dash" aria-hidden="true">—</span>
                    {/if}
                  </span>

                  <span
                    class="split-pane pane-right"
                    class:is-empty={!showRight}
                    class:pane-added={row.subdir.presence === "only_right"}
                    class:pane-modified={row.tone === "modified" && showRight}
                    style:padding-left="{10 + row.depth * INDENT_PX}px"
                  >
                    {#if showRight}
                      <span class="chevron" class:is-open={row.expanded} aria-hidden="true">
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
                          <polyline points="9 18 15 12 9 6" />
                        </svg>
                      </span>
                      <FileTypeIcon
                        kind="folder"
                        name={row.subdir.name}
                        expanded={row.expanded}
                        tone={toneToIconTone(row.tone)}
                      />
                      <span class="row-name" title={row.subdir.relative_path}>
                        {row.subdir.name}
                      </span>
                      <span class="row-meta">
                        <span class="dir-deltas mono">
                          {#if dirFiles.added > 0}
                            <span class="delta-pill tone-added">+{i18n.formatNumber(dirFiles.added)}</span>
                          {/if}
                          {#if dirFiles.modified > 0}
                            <span class="delta-pill tone-modified">~{i18n.formatNumber(dirFiles.modified)}</span>
                          {/if}
                          {#if dirFiles.removed > 0}
                            <span class="delta-pill tone-removed">−{i18n.formatNumber(dirFiles.removed)}</span>
                          {/if}
                          {#if dirFiles.error > 0}
                            <span class="delta-pill tone-error">!{i18n.formatNumber(dirFiles.error)}</span>
                          {/if}
                        </span>
                        <span class="row-reveal">
                          <CopyButton
                            value={row.subdir.name}
                            kind="folderName"
                            variant="icon"
                            size="xs"
                          />
                          <CopyButton
                            value={joinFullPath(normalizedRightRoot, row.subdir.relative_path)}
                            kind="path"
                            variant="icon"
                            size="xs"
                          />
                          {#if normalizedRightRoot}
                            <RevealInExplorerButton
                              path={normalizedRightRoot}
                              relativePath={row.subdir.relative_path}
                              variant="icon"
                              size="xs"
                            />
                          {/if}
                        </span>
                      </span>
                    {:else}
                      <span class="split-empty-dash" aria-hidden="true">—</span>
                    {/if}
                  </span>
                </div>
              {:else if row.kind === "file"}
                {@const showLeft = Boolean(row.file.left)}
                {@const showRight = Boolean(row.file.right)}
                {@const leftFileName = row.file.left_name ?? row.file.name}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <div
                  role="treeitem"
                  tabindex="-1"
                  aria-level={row.depth + 1}
                  aria-selected={isSelected}
                  class="tree-row is-split-row is-file status-{row.tone}"
                  class:is-selected={isSelected}
                  style:height="{ROW_HEIGHT}px"
                  onclick={() => selectRow(row)}
                >
                  <span
                    class="split-pane pane-left"
                    class:is-empty={!showLeft}
                    class:pane-removed={row.file.presence === "only_left"}
                    class:pane-modified={row.tone === "modified" && showLeft}
                    style:padding-left="{10 + row.depth * INDENT_PX}px"
                  >
                    {#if row.file.left}
                      <span class="chevron-spacer" aria-hidden="true"></span>
                      <FileTypeIcon
                        kind="file"
                        name={leftFileName}
                        tone={toneToIconTone(row.tone)}
                      />
                      <span
                        class="row-name"
                        class:is-removed={row.tone === "removed"}
                        title={row.file.relative_path}
                      >
                        {#if isSearchActive}
                          {@render highlightedText(leftFileName)}
                        {:else}
                          {leftFileName}
                        {/if}
                      </span>
                      {#if row.searchParentDir}
                        <span class="row-dir-path mono" title={row.searchParentDir}>
                          {@render highlightedText(row.searchParentDir)}/
                        </span>
                      {/if}
                      <span class="row-meta">
                        {#if isErroredFileEntry(row.file.left)}
                          <span class="error-preview" title={row.file.left.error}>
                            {row.file.left.error}
                          </span>
                        {:else if isHashedFileEntry(row.file.left)}
                          <span class="hash-preview">
                            <CopyButton
                              value={row.file.left.hash}
                              kind="hash"
                              variant="pill"
                              label={formatShortHash(row.file.left.hash)}
                            />
                          </span>
                        {/if}
                        {#if row.file.left.size != null}
                          <span class="meta-size mono">
                            {i18n.formatBytes(row.file.left.size)}
                          </span>
                        {/if}
                        <span class="row-reveal">
                          <CopyButton
                            value={leftFileName}
                            kind="name"
                            variant="icon"
                            size="xs"
                          />
                          <CopyButton
                            value={joinFullPath(normalizedLeftRoot, row.file.relative_path)}
                            kind="path"
                            variant="icon"
                            size="xs"
                          />
                          {#if normalizedLeftRoot}
                            <RevealInExplorerButton
                              path={normalizedLeftRoot}
                              relativePath={row.file.relative_path}
                              variant="icon"
                              size="xs"
                            />
                          {/if}
                        </span>
                      </span>
                    {:else}
                      <span class="split-empty-dash" aria-hidden="true">—</span>
                    {/if}
                  </span>

                  <span
                    class="split-pane pane-right"
                    class:is-empty={!showRight}
                    class:pane-added={row.file.presence === "only_right"}
                    class:pane-modified={row.tone === "modified" && showRight}
                    style:padding-left="{10 + row.depth * INDENT_PX}px"
                  >
                    {#if row.file.right}
                      <span class="chevron-spacer" aria-hidden="true"></span>
                      <FileTypeIcon
                        kind="file"
                        name={row.file.name}
                        tone={toneToIconTone(row.tone)}
                      />
                      <span class="row-name" title={row.file.relative_path}>
                        {#if isSearchActive}
                          {@render highlightedText(row.file.name)}
                        {:else}
                          {row.file.name}
                        {/if}
                      </span>
                      {#if row.searchParentDir}
                        <span class="row-dir-path mono" title={row.searchParentDir}>
                          {@render highlightedText(row.searchParentDir)}/
                        </span>
                      {/if}
                      <span class="row-meta">
                        {#if isErroredFileEntry(row.file.right)}
                          <span class="error-preview" title={row.file.right.error}>
                            {row.file.right.error}
                          </span>
                        {:else if isHashedFileEntry(row.file.right)}
                          <span class="hash-preview">
                            <CopyButton
                              value={row.file.right.hash}
                              kind="hash"
                              variant="pill"
                              label={formatShortHash(row.file.right.hash)}
                            />
                          </span>
                        {/if}
                        {#if row.file.right.size != null}
                          <span class="meta-size mono">
                            {i18n.formatBytes(row.file.right.size)}
                          </span>
                        {/if}
                        <span class="row-reveal">
                          <CopyButton
                            value={row.file.name}
                            kind="name"
                            variant="icon"
                            size="xs"
                          />
                          <CopyButton
                            value={joinFullPath(normalizedRightRoot, row.file.relative_path)}
                            kind="path"
                            variant="icon"
                            size="xs"
                          />
                          {#if normalizedRightRoot}
                            <RevealInExplorerButton
                              path={normalizedRightRoot}
                              relativePath={row.file.relative_path}
                              variant="icon"
                              size="xs"
                            />
                          {/if}
                        </span>
                      </span>
                    {:else}
                      <span class="split-empty-dash" aria-hidden="true">—</span>
                    {/if}
                  </span>
                </div>
              {:else if row.kind === "loading"}
                <div
                  class="tree-row is-placeholder"
                  style:height="{ROW_HEIGHT}px"
                  style:padding-left="{28 + row.depth * INDENT_PX}px"
                >
                  <span class="placeholder-text">{i18n.t("diff.tree.loadingDir")}</span>
                </div>
              {:else if row.kind === "empty"}
                <div
                  class="tree-row is-placeholder"
                  style:height="{ROW_HEIGHT}px"
                  style:padding-left="{28 + row.depth * INDENT_PX}px"
                >
                  <span class="placeholder-text">{row.filtered === "status" ? i18n.t("diff.tree.statusFilteredEmptyDir") : row.filtered === "unchanged" ? i18n.t("diff.tree.filteredEmptyDir") : i18n.t("diff.tree.emptyDir")}</span>
                </div>
              {:else if row.kind === "error"}
                <div
                  class="tree-row is-placeholder is-load-error"
                  style:height="{ROW_HEIGHT}px"
                  style:padding-left="{28 + row.depth * INDENT_PX}px"
                >
                  <span class="placeholder-text" title={row.message}>{row.message}</span>
                  <button
                    type="button"
                    class="retry-link"
                    onclick={() => void fetchDirectory(diffId, row.parentPath, loadEpoch)}
                  >
                    {i18n.t("diff.tree.retry")}
                  </button>
                </div>
              {:else if row.kind === "loadMore"}
                <button
                  type="button"
                  role="treeitem"
                  tabindex="-1"
                  aria-selected={isSelected}
                  class="tree-row is-load-more"
                  class:is-selected={isSelected}
                  style:height="{ROW_HEIGHT}px"
                  disabled={row.loading}
                  onclick={() => void loadMoreSearchResults()}
                >
                  {#if row.loading}
                    <span class="mini-spinner" aria-hidden="true"></span>
                    <span>{i18n.t("diff.tree.loadingMoreResults")}</span>
                  {:else}
                    <span>
                      {i18n.t("diff.tree.loadMoreResults", {
                        loaded: i18n.formatNumber(row.loaded),
                        total: i18n.formatNumber(row.total),
                      })}
                    </span>
                  {/if}
                </button>
              {/if}
            {:else if row.kind === "dir"}
              {@const dirFiles = row.subdir.status_summary.files}
              {@const dirRevealRoot = resolveRowRevealRoot(row.subdir.presence)}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                role="treeitem"
                tabindex="-1"
                aria-expanded={row.expanded}
                aria-level={row.depth + 1}
                aria-selected={isSelected}
                class="tree-row is-dir status-{row.tone}"
                class:is-selected={isSelected}
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{10 + row.depth * INDENT_PX}px"
                onclick={() => {
                  selectRow(row);
                  toggleDirectory(row.subdir.relative_path);
                }}
              >
                <span class="chevron" class:is-open={row.expanded} aria-hidden="true">
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
                    <polyline points="9 18 15 12 9 6" />
                  </svg>
                </span>

                <FileTypeIcon
                  kind="folder"
                  name={row.subdir.name}
                  expanded={row.expanded}
                  tone={toneToIconTone(row.tone)}
                />

                <span
                  class="row-name"
                  class:is-removed={row.tone === "removed"}
                  title={row.subdir.relative_path}
                >
                  {row.subdir.name}
                </span>

                <span class="row-meta">
                  {#if row.subdir.type_conflict}
                    <Badge tone="danger">{i18n.t("diff.tree.typeConflictBadge")}</Badge>
                  {/if}
                  {#if row.subdir.name_case_differs}
                    <Badge tone="info">{i18n.t("diff.tree.caseDiffBadge")}</Badge>
                  {/if}

                  <span class="dir-deltas mono">
                    {#if dirFiles.added > 0}
                      <span class="delta-pill tone-added">+{i18n.formatNumber(dirFiles.added)}</span>
                    {/if}
                    {#if dirFiles.modified > 0}
                      <span class="delta-pill tone-modified">~{i18n.formatNumber(dirFiles.modified)}</span>
                    {/if}
                    {#if dirFiles.removed > 0}
                      <span class="delta-pill tone-removed">−{i18n.formatNumber(dirFiles.removed)}</span>
                    {/if}
                    {#if dirFiles.error > 0}
                      <span class="delta-pill tone-error">!{i18n.formatNumber(dirFiles.error)}</span>
                    {/if}
                  </span>

                  <span class="row-reveal">
                    <CopyButton
                      value={row.subdir.name}
                      kind="folderName"
                      variant="icon"
                      size="xs"
                    />
                    <CopyButton
                      value={joinFullPath(dirRevealRoot, row.subdir.relative_path)}
                      kind="path"
                      variant="icon"
                      size="xs"
                    />
                    {#if dirRevealRoot}
                      <RevealInExplorerButton
                        path={dirRevealRoot}
                        relativePath={row.subdir.relative_path}
                        variant="icon"
                        size="xs"
                      />
                    {/if}
                  </span>
                </span>
              </div>
            {:else if row.kind === "file"}
              {@const sizeText = formatFileSizeSummary(row.file)}
              {@const rightEntry = row.file.right}
              {@const leftEntry = row.file.left}
              {@const previewEntry = rightEntry ?? leftEntry}
              {@const fileRevealRoot = resolveRowRevealRoot(row.file.presence)}
              <!-- svelte-ignore a11y_click_events_have_key_events -->
              <div
                role="treeitem"
                tabindex="-1"
                aria-level={row.depth + 1}
                aria-selected={isSelected}
                class="tree-row is-file status-{row.tone}"
                class:is-selected={isSelected}
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{10 + row.depth * INDENT_PX}px"
                onclick={() => selectRow(row)}
              >
                <span class="chevron-spacer" aria-hidden="true"></span>

                <FileTypeIcon
                  kind="file"
                  name={row.file.name}
                  tone={toneToIconTone(row.tone)}
                />

                <span
                  class="row-name"
                  class:is-removed={row.tone === "removed"}
                  title={row.file.relative_path}
                >
                  {#if isSearchActive}
                    {@render highlightedText(row.file.name)}
                  {:else}
                    {row.file.name}
                  {/if}
                </span>

                {#if row.searchParentDir}
                  <span class="row-dir-path mono" title={row.searchParentDir}>
                    {@render highlightedText(row.searchParentDir)}/
                  </span>
                {/if}

                <span class="row-meta">
                  {#if row.file.type_conflict}
                    <Badge tone="danger">{i18n.t("diff.tree.typeConflictBadge")}</Badge>
                  {/if}
                  {#if row.file.name_case_differs}
                    <Badge tone="info">{i18n.t("diff.tree.caseDiffBadge")}</Badge>
                  {/if}
                  {#if row.file.outcome === "metadata_changed"}
                    <Badge tone="warning">{i18n.t("diff.tree.metadataOnlyBadge")}</Badge>
                  {/if}

                  {#if previewEntry && isErroredFileEntry(previewEntry)}
                    <span class="error-preview" title={previewEntry.error}>
                      {previewEntry.error}
                    </span>
                  {:else if previewEntry && isHashedFileEntry(previewEntry)}
                    <span class="hash-preview">
                      <CopyButton
                        value={previewEntry.hash}
                        kind="hash"
                        variant="pill"
                        label={formatShortHash(previewEntry.hash)}
                      />
                    </span>
                  {/if}

                  {#if sizeText}
                    <span class="meta-size mono">{sizeText}</span>
                  {/if}

                  <span class="row-reveal">
                    <CopyButton
                      value={row.file.name}
                      kind="name"
                      variant="icon"
                      size="xs"
                    />
                    <CopyButton
                      value={joinFullPath(fileRevealRoot, row.file.relative_path)}
                      kind="path"
                      variant="icon"
                      size="xs"
                    />
                    {#if fileRevealRoot}
                      <RevealInExplorerButton
                        path={fileRevealRoot}
                        relativePath={row.file.relative_path}
                        variant="icon"
                        size="xs"
                      />
                    {/if}
                  </span>
                </span>
              </div>
            {:else if row.kind === "loading"}
              <div
                class="tree-row is-placeholder"
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{28 + row.depth * INDENT_PX}px"
              >
                <span class="placeholder-text">{i18n.t("diff.tree.loadingDir")}</span>
              </div>
            {:else if row.kind === "empty"}
              <div
                class="tree-row is-placeholder"
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{28 + row.depth * INDENT_PX}px"
              >
                <span class="placeholder-text">{row.filtered === "status" ? i18n.t("diff.tree.statusFilteredEmptyDir") : row.filtered === "unchanged" ? i18n.t("diff.tree.filteredEmptyDir") : i18n.t("diff.tree.emptyDir")}</span>
              </div>
            {:else if row.kind === "error"}
              <div
                class="tree-row is-placeholder is-load-error"
                style:height="{ROW_HEIGHT}px"
                style:padding-left="{28 + row.depth * INDENT_PX}px"
              >
                <span class="placeholder-text" title={row.message}>{row.message}</span>
                <button
                  type="button"
                  class="retry-link"
                  onclick={() => void fetchDirectory(diffId, row.parentPath, loadEpoch)}
                >
                  {i18n.t("diff.tree.retry")}
                </button>
              </div>
            {:else if row.kind === "loadMore"}
              <button
                type="button"
                role="treeitem"
                tabindex="-1"
                aria-selected={isSelected}
                class="tree-row is-load-more"
                class:is-selected={isSelected}
                style:height="{ROW_HEIGHT}px"
                disabled={row.loading}
                onclick={() => void loadMoreSearchResults()}
              >
                {#if row.loading}
                  <span class="mini-spinner" aria-hidden="true"></span>
                  <span>{i18n.t("diff.tree.loadingMoreResults")}</span>
                {:else}
                  <span>
                    {i18n.t("diff.tree.loadMoreResults", {
                      loaded: i18n.formatNumber(row.loaded),
                      total: i18n.formatNumber(row.total),
                    })}
                  </span>
                {/if}
              </button>
            {/if}
          {/each}
        </div>
      </div>
    </div>
      </div>

      {#if inspectorOpen && selectedFileEntry}
        <div class="inspector-slot">
          <DiffFileInspector
            {diffId}
            entry={selectedFileEntry}
            {leftLabel}
            {rightLabel}
            leftRootPath={normalizedLeftRoot}
            rightRootPath={normalizedRightRoot}
            onClose={() => (inspectorDismissed = true)}
          />
        </div>
      {/if}
    </div>

    {#if selectedRow && (selectedRow.kind === "dir" || (selectedRow.kind === "file" && !inspectorOpen))}
      <div class="selection-bar status-{selectedRow.tone}">
        {#if selectedRow.kind === "file"}
          <div class="selection-head">
            <code class="selection-path selectable" title={selectedRow.file.relative_path}>
              {selectedRow.file.relative_path}
            </code>
            <CopyButton value={selectedRow.file.name} kind="name" variant="chip" />
            <CopyButton
              value={joinFullPath(
                resolveRowRevealRoot(selectedRow.file.presence),
                selectedRow.file.relative_path,
              )}
              kind="path"
              variant="chip"
            />
            <Badge
              tone={selectedRow.tone === "added"
                ? "success"
                : selectedRow.tone === "modified"
                  ? "warning"
                  : selectedRow.tone === "removed" || selectedRow.tone === "error"
                    ? "danger"
                    : selectedRow.tone === "moved"
                      ? "info"
                      : "neutral"}
            >
              {toneLabel(selectedRow.tone)}
            </Badge>
            <Button variant="ghost" size="sm" onclick={() => (inspectorDismissed = false)}>
              {i18n.t("diff.tree.openInspector")}
            </Button>
          </div>
          <div class="selection-details mono">
            {#if selectedRow.file.left}
              <span class="side-detail">
                <strong>{i18n.t("diff.tree.beforeLabel")}:</strong>
                {#if isHashedFileEntry(selectedRow.file.left)}
                  <CopyButton
                    value={selectedRow.file.left.hash}
                    kind="hash"
                    variant="pill"
                    label={formatShortHash(selectedRow.file.left.hash)}
                  />
                {:else}
                  <span class="err-text">{selectedRow.file.left.error}</span>
                {/if}
                {#if selectedRow.file.left.size != null}
                  · {i18n.formatBytes(selectedRow.file.left.size)}
                {/if}
              </span>
            {/if}
            {#if selectedRow.file.right}
              <span class="side-detail">
                <strong>{i18n.t("diff.tree.afterLabel")}:</strong>
                {#if isHashedFileEntry(selectedRow.file.right)}
                  <CopyButton
                    value={selectedRow.file.right.hash}
                    kind="hash"
                    variant="pill"
                    label={formatShortHash(selectedRow.file.right.hash)}
                  />
                {:else}
                  <span class="err-text">{selectedRow.file.right.error}</span>
                {/if}
                {#if selectedRow.file.right.size != null}
                  · {i18n.formatBytes(selectedRow.file.right.size)}
                {/if}
              </span>
            {/if}
          </div>
        {:else}
          {@const dirSelectionRevealRoot = resolveRowRevealRoot(selectedRow.subdir.presence)}
          <div class="selection-head">
            <code class="selection-path selectable" title={selectedRow.subdir.relative_path}>
              {selectedRow.subdir.relative_path}/
            </code>
            <span class="selection-meta">
              {i18n.t("diff.tree.dirSummary", {
                files: i18n.formatNumber(selectedRow.subdir.direct_file_count),
                dirs: i18n.formatNumber(selectedRow.subdir.direct_subdir_count),
              })}
            </span>
            <CopyButton value={selectedRow.subdir.name} kind="folderName" variant="chip" />
            <CopyButton
              value={joinFullPath(dirSelectionRevealRoot, selectedRow.subdir.relative_path)}
              kind="path"
              variant="chip"
            />
            {#if dirSelectionRevealRoot}
              <RevealInExplorerButton
                path={dirSelectionRevealRoot}
                relativePath={selectedRow.subdir.relative_path}
                variant="chip"
              />
            {/if}
          </div>
        {/if}
      </div>
    {/if}
    {/if}
  {/if}
</Card>

<style>
  .header-actions {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .export-btn-icon {
    width: 14px;
    height: 14px;
    flex-shrink: 0;
  }

  /* ---- Real-Time Search Bar ---- */
  .search-bar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    height: 36px;
    padding: 0 8px 0 11px;
    margin-bottom: var(--space-2);
    border: 1px solid var(--border-default);
    border-radius: var(--radius-md);
    background-color: var(--bg-canvas);
    transition:
      border-color var(--transition-fast),
      box-shadow var(--transition-fast),
      background-color var(--transition-fast);
  }

  .search-bar:hover {
    border-color: var(--border-strong);
  }

  .search-bar:focus-within {
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
    background-color: var(--bg-surface);
  }

  .search-bar.is-active {
    border-color: var(--accent-border);
  }

  .search-icon {
    width: 15px;
    height: 15px;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .search-bar:focus-within .search-icon,
  .search-bar.is-active .search-icon {
    color: var(--accent-text);
  }

  .search-input {
    flex: 1 1 auto;
    min-width: 0;
    height: 100%;
    border: none;
    background: transparent;
    color: var(--text-primary);
    font-size: var(--text-sm);
    outline: none;
  }

  .search-input::placeholder {
    color: var(--text-muted);
  }

  .search-input::-webkit-search-cancel-button {
    -webkit-appearance: none;
    appearance: none;
  }

  .search-accessories {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .search-ext-badge {
    padding: 1px 6px;
    border-radius: var(--radius-sm);
    background-color: var(--accent-soft);
    border: 1px solid var(--accent-border);
    color: var(--accent-text);
    font-size: 0.7rem;
    font-weight: 600;
  }

  .search-count {
    padding: 2px 7px;
    border-radius: var(--radius-full);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: 0.7rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }

  .search-kbd {
    padding: 2px 6px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    color: var(--text-muted);
    font-size: 0.68rem;
    line-height: 1.2;
    white-space: nowrap;
  }

  .search-clear-btn {
    width: 22px;
    height: 22px;
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .search-clear-btn:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .search-clear-btn:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .search-clear-btn svg {
    width: 13px;
    height: 13px;
  }

  .empty-actions {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
  }

  /* ---- Quick-Filter & Legend Toolbar ---- */
  .tree-toolbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-2) var(--space-3);
    margin-bottom: var(--space-3);
    padding: 6px var(--space-3);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
  }

  .quick-filter-toggle {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 10px 0 6px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .quick-filter-toggle:hover {
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .quick-filter-toggle:focus-visible {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .quick-filter-toggle.is-active {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
  }

  .quick-filter-toggle.is-active:hover {
    border-color: var(--accent);
  }

  .switch-track {
    position: relative;
    width: 28px;
    height: 16px;
    padding: 2px;
    border-radius: var(--radius-full);
    background-color: var(--border-strong);
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
    transition: background-color var(--transition-fast);
  }

  .quick-filter-toggle.is-active .switch-track {
    background-color: var(--accent);
  }

  .switch-thumb {
    width: 12px;
    height: 12px;
    border-radius: var(--radius-full);
    background-color: var(--bg-surface);
    box-shadow: var(--shadow-xs);
    transform: translateX(0);
    transition: transform var(--transition-fast);
  }

  .quick-filter-toggle.is-active .switch-thumb {
    background-color: var(--text-inverse);
    transform: translateX(12px);
  }

  .switch-label {
    line-height: 1;
  }

  .switch-count {
    padding: 1px 6px;
    border-radius: var(--radius-full);
    background-color: var(--bg-subtle);
    color: var(--text-muted);
    font-size: 0.7rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .quick-filter-toggle.is-active .switch-count {
    background-color: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--accent-text);
  }

  /* ---- Status Filter Chips ---- */
  .status-filters {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }

  .status-chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    height: 28px;
    padding: 0 8px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    font-size: var(--text-xs);
    font-weight: 500;
    white-space: nowrap;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      opacity var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .status-chip.tone-added {
    border-color: var(--tone-success-border);
    background-color: color-mix(in srgb, var(--tone-success-bg) 65%, var(--bg-surface));
  }

  .status-chip.tone-modified {
    border-color: var(--tone-warning-border);
    background-color: color-mix(in srgb, var(--tone-warning-bg) 65%, var(--bg-surface));
  }

  .status-chip.tone-removed,
  .status-chip.tone-error {
    border-color: var(--tone-danger-border);
    background-color: color-mix(in srgb, var(--tone-danger-bg) 65%, var(--bg-surface));
  }

  .status-chip.tone-unchanged {
    border-color: var(--tone-neutral-border);
    background-color: var(--tone-neutral-bg);
  }

  .status-chip.is-zero:not(.is-active) {
    opacity: 0.56;
  }

  .status-filters.has-active .status-chip:not(.is-active) {
    opacity: 0.42;
  }

  .status-chip:hover {
    opacity: 1;
    filter: brightness(0.98);
  }

  .status-chip:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .status-chip.is-active {
    opacity: 1;
    font-weight: 600;
    border-color: currentColor;
    box-shadow: inset 0 0 0 1px currentColor;
  }

  .status-chip.tone-added.is-active {
    background-color: var(--tone-success-bg);
  }

  .status-chip.tone-modified.is-active {
    background-color: var(--tone-warning-bg);
  }

  .status-chip.tone-removed.is-active,
  .status-chip.tone-error.is-active {
    background-color: var(--tone-danger-bg);
  }

  .chip-symbol {
    font-weight: 700;
    line-height: 1;
  }

  .chip-count {
    padding: 1px 5px;
    border-radius: var(--radius-full);
    background-color: color-mix(in srgb, currentColor 13%, transparent);
    font-size: 0.69rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .status-reset-btn {
    height: 26px;
    padding: 0 8px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .status-reset-btn:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .status-reset-btn:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  /* ---- Unified / Side-by-Side Switcher ---- */
  .view-switch {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .view-switch-btn {
    height: 26px;
    padding: 0 9px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .view-switch-btn:hover:not(.is-active) {
    color: var(--text-primary);
  }

  .view-switch-btn.is-active {
    background-color: var(--bg-elevated);
    color: var(--text-primary);
    box-shadow: var(--shadow-xs);
  }

  .view-switch-btn svg {
    width: 13px;
    height: 13px;
    flex-shrink: 0;
  }

  /* ---- Split-Screen Column Header ---- */
  .split-header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    border: 1px solid var(--border-subtle);
    border-bottom: none;
    border-radius: var(--radius-md) var(--radius-md) 0 0;
    background-color: var(--bg-subtle);
  }

  .split-col-head {
    min-width: 0;
    padding: 6px var(--space-3);
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: var(--text-xs);
  }

  .split-col-head.is-right {
    border-left: 1px solid var(--border-subtle);
  }

  .split-dot {
    width: 7px;
    height: 7px;
    border-radius: var(--radius-full);
    flex-shrink: 0;
  }

  .split-dot.is-before {
    background-color: var(--tone-info);
  }

  .split-dot.is-after {
    background-color: var(--accent);
  }

  .split-col-role {
    font-weight: 600;
    color: var(--text-primary);
    white-space: nowrap;
  }

  .split-col-name {
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .tree-notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    font-size: var(--text-sm);
  }

  .tree-notice.is-error {
    background-color: var(--tone-danger-bg);
    border: 1px solid var(--tone-danger-border);
    color: var(--tone-danger);
  }

  .tree-status-note {
    padding: var(--space-5);
    text-align: center;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }

  .tree-empty-filtered {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-3);
    padding: var(--space-6) var(--space-4);
    border: 1px dashed var(--border-default);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    text-align: center;
  }

  .tree-empty-filtered-text {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .mini-spinner {
    width: 14px;
    height: 14px;
    border-radius: var(--radius-full);
    border: 2px solid var(--border-strong);
    border-right-color: var(--accent);
    animation: tree-spin 0.7s linear infinite;
    flex-shrink: 0;
  }

  /* ---- Tree + File Detail Inspector Layout ---- */
  .tree-workspace {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
    align-items: stretch;
  }

  .tree-workspace.has-inspector {
    grid-template-columns: minmax(0, 1fr) 340px;
  }

  .tree-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .inspector-slot {
    min-width: 0;
    display: flex;
    flex-direction: column;
  }

  .tree-workspace.is-split .inspector-slot :global(.inspector-panel) {
    max-height: calc(min(68vh, 820px) + 33px);
  }

  /* ---- Virtualized Tree Viewport ---- */
  .tree-viewport {
    position: relative;
    height: min(68vh, 820px);
    min-height: 280px;
    overflow-y: auto;
    overflow-x: hidden;
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-md);
    background-color: var(--bg-canvas);
  }

  .tree-viewport.is-split {
    border-radius: 0 0 var(--radius-md) var(--radius-md);
  }

  /* ---- Split-Screen Rows ---- */
  .tree-row.is-split-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 0;
    padding: 0;
    border-left: none;
    background: transparent;
  }

  .tree-row.is-split-row:hover {
    background-color: color-mix(in srgb, var(--bg-hover) 55%, transparent);
  }

  .tree-row.is-split-row.is-selected {
    outline: 1px solid var(--accent-border);
    outline-offset: -1px;
  }

  .split-pane {
    height: 100%;
    min-width: 0;
    padding-right: var(--space-3);
    border-left: 3px solid transparent;
    display: flex;
    align-items: center;
    gap: 7px;
  }

  .split-pane.pane-right {
    border-left: 1px solid var(--border-subtle);
  }

  .split-pane.pane-added {
    border-left: 3px solid var(--tone-success);
    background-color: color-mix(in srgb, var(--tone-success-bg) 72%, transparent);
  }

  .split-pane.pane-removed {
    border-left: 3px solid var(--tone-danger);
    background-color: color-mix(in srgb, var(--tone-danger-bg) 72%, transparent);
  }

  .split-pane.pane-modified {
    border-left: 3px solid var(--tone-warning);
    background-color: color-mix(in srgb, var(--tone-warning-bg) 65%, transparent);
  }

  .split-pane.is-empty {
    background-color: color-mix(in srgb, var(--bg-subtle) 45%, transparent);
  }

  .split-empty-dash {
    font-size: var(--text-xs);
    color: var(--border-strong);
    user-select: none;
  }

  .tree-viewport:focus-visible {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .tree-spacer {
    position: relative;
    width: 100%;
  }

  .tree-window {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    will-change: transform;
  }

  /* ---- Color-Coded Tree Rows ---- */
  .tree-row {
    width: 100%;
    padding-right: var(--space-3);
    border: none;
    border-left: 3px solid transparent;
    border-bottom: 1px solid color-mix(in srgb, var(--border-subtle) 55%, transparent);
    background: transparent;
    display: flex;
    align-items: center;
    gap: 7px;
    text-align: left;
    font-size: var(--text-sm);
    color: var(--text-primary);
    cursor: pointer;
    transition: background-color var(--transition-fast);
  }

  .row-reveal {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    opacity: 0;
    transition: opacity var(--transition-fast);
  }

  .tree-row:hover .row-reveal,
  .tree-row:focus-within .row-reveal,
  .tree-row.is-selected .row-reveal {
    opacity: 1;
  }

  .tree-row.is-dir {
    font-weight: 500;
  }

  /* Green: Added */
  .tree-row.status-added {
    border-left-color: var(--tone-success);
    background-color: color-mix(in srgb, var(--tone-success-bg) 72%, transparent);
  }

  .tree-row.status-added:hover {
    background-color: color-mix(in srgb, var(--tone-success-bg) 100%, var(--bg-hover));
  }

  /* Yellow / Amber: Modified */
  .tree-row.status-modified {
    border-left-color: var(--tone-warning);
    background-color: color-mix(in srgb, var(--tone-warning-bg) 72%, transparent);
  }

  .tree-row.status-modified:hover {
    background-color: color-mix(in srgb, var(--tone-warning-bg) 100%, var(--bg-hover));
  }

  /* Red: Removed */
  .tree-row.status-removed {
    border-left-color: var(--tone-danger);
    background-color: color-mix(in srgb, var(--tone-danger-bg) 72%, transparent);
  }

  .tree-row.status-removed:hover {
    background-color: color-mix(in srgb, var(--tone-danger-bg) 100%, var(--bg-hover));
  }

  /* Blue: Moved / Info */
  .tree-row.status-moved {
    border-left-color: var(--tone-info);
    background-color: color-mix(in srgb, var(--tone-info-bg) 72%, transparent);
  }

  .tree-row.status-moved:hover {
    background-color: color-mix(in srgb, var(--tone-info-bg) 100%, var(--bg-hover));
  }

  /* Gray: Unchanged */
  .tree-row.status-unchanged {
    border-left-color: transparent;
    color: var(--text-secondary);
  }

  .tree-row.status-unchanged:hover {
    background-color: var(--bg-hover);
  }

  /* Error */
  .tree-row.status-error {
    border-left-color: var(--tone-danger);
    background-color: color-mix(in srgb, var(--tone-danger-bg) 90%, transparent);
  }

  .tree-row.status-error:hover {
    background-color: var(--tone-danger-bg);
  }

  /* Active selection highlight */
  .tree-row.is-selected {
    outline: 1px solid var(--accent-border);
    outline-offset: -1px;
    background-color: color-mix(in srgb, var(--accent-soft) 75%, var(--bg-surface));
  }

  .chevron,
  .chevron-spacer {
    width: 16px;
    height: 16px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .chevron {
    transition: transform var(--transition-fast);
  }

  .chevron.is-open {
    transform: rotate(90deg);
  }

  .chevron svg {
    width: 13px;
    height: 13px;
  }

  .tone-added {
    color: var(--tone-success);
  }

  .tone-modified {
    color: var(--tone-warning);
  }

  .tone-removed {
    color: var(--tone-danger);
  }

  .tone-moved {
    color: var(--tone-info);
  }

  .tone-unchanged {
    color: var(--text-muted);
  }

  .tone-error {
    color: var(--tone-danger);
  }

  .row-name {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row-name.is-removed {
    text-decoration: line-through;
    opacity: 0.85;
  }

  .row-dir-path {
    flex: 0 1 auto;
    max-width: 42%;
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .search-hit {
    padding: 0 2px;
    border-radius: 3px;
    background-color: color-mix(in srgb, var(--accent) 24%, transparent);
    color: var(--text-primary);
    font-weight: 600;
  }

  .tree-row.is-load-more {
    justify-content: center;
    gap: var(--space-2);
    border-left: none;
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: 600;
    background-color: var(--bg-subtle);
  }

  .tree-row.is-load-more:hover:not(:disabled) {
    background-color: var(--bg-hover);
  }

  .tree-row.is-load-more:disabled {
    opacity: 0.7;
    cursor: wait;
  }

  .row-meta {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
    margin-left: var(--space-2);
  }

  .dir-deltas {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 0.72rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }

  .delta-pill {
    padding: 0 5px;
    border-radius: var(--radius-full);
    background-color: color-mix(in srgb, currentColor 12%, transparent);
  }

  .hash-preview {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .error-preview {
    max-width: 220px;
    font-size: var(--text-xs);
    color: var(--tone-danger);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .meta-size {
    min-width: 68px;
    text-align: right;
    font-size: var(--text-xs);
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .tree-row.is-placeholder {
    cursor: default;
    color: var(--text-muted);
    font-size: var(--text-xs);
  }

  .tree-row.is-load-error {
    color: var(--tone-danger);
  }

  .placeholder-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .retry-link {
    margin-left: auto;
    border: none;
    background: transparent;
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: 600;
    text-decoration: underline;
  }

  /* ---- Bottom Quick-Selection Bar ---- */
  .selection-bar {
    margin-top: var(--space-3);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    border-left: 3px solid var(--border-strong);
    background-color: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .selection-bar.status-added {
    border-left-color: var(--tone-success);
  }

  .selection-bar.status-modified {
    border-left-color: var(--tone-warning);
  }

  .selection-bar.status-removed,
  .selection-bar.status-error {
    border-left-color: var(--tone-danger);
  }

  .selection-bar.status-moved {
    border-left-color: var(--tone-info);
  }

  .selection-head {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .selection-path {
    flex: 1 1 auto;
    min-width: 0;
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .selection-meta {
    font-size: var(--text-xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .selection-details {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-4);
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .side-detail {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .side-detail strong {
    font-weight: 600;
    color: var(--text-muted);
  }

  .err-text {
    color: var(--tone-danger);
  }

  @keyframes tree-spin {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .switch-thumb {
      transition: none;
    }
  }

  @media (max-width: 920px) {
    .tree-workspace.has-inspector {
      grid-template-columns: minmax(0, 1fr);
    }

    .inspector-slot :global(.inspector-panel) {
      max-height: 360px;
    }
  }

  @media (max-width: 720px) {
    .hash-preview {
      display: none;
    }
  }
</style>
