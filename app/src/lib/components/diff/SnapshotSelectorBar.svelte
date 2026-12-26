<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import {
    compareLiveFolder,
    compareSnapshots,
    formatDialogError,
    formatDiffError,
    formatIpcError,
    formatSnapshotError,
    inspectSnapshot,
    isBulkHashIpcError,
    isTauriRuntime,
    loadSnapshot,
    pickLiveCompareFolder,
    pickSnapshotFile,
    precheckDiff,
    precheckLiveCompare,
    type ClassifiedPathEntry,
    type RecentFileEntry,
  } from "../../api";
  import {
    getAppStores,
    type DiffSnapshotSelection,
    type DiffTargetMode,
  } from "../../stores";
  import type {
    CompareSnapshotsResponse,
    LoadedSnapshotSummary,
    PrecheckReport,
    SnapshotInput,
    SnapshotInspectionResponse,
  } from "../../types";
  import {
    formatAlgorithmName,
    getBaseName,
    getParentDir,
    normalizePathKey,
  } from "../../utils/paths";
  import { Badge, Button } from "../ui";

  type SlotSide = "left" | "right";

  interface Props {
    /** Optional callback invoked right after a comparison finishes and is stored in the session. */
    onCompared?: (diffId: number, response: CompareSnapshotsResponse) => void;
  }

  interface InspectCacheEntry {
    loading: boolean;
    data: SnapshotInspectionResponse | null;
    error: string | null;
  }

  interface UnlockPromptState {
    side: SlotSide;
    path: string;
    fileName: string;
    password: string;
    showPassword: boolean;
    submitting: boolean;
    error: string | null;
    resolve: (loadedId: number | null) => void;
  }

  let { onCompared }: Props = $props();

  const { app, dragDrop, i18n, settings, shortcuts, workspace } = getAppStores();

  const leftZoneId = `diff-slot-left-${Math.random().toString(36).slice(2, 9)}`;
  const rightZoneId = `diff-slot-right-${Math.random().toString(36).slice(2, 9)}`;

  let leftSlotEl = $state<HTMLElement | null>(null);
  let rightSlotEl = $state<HTMLElement | null>(null);

  let openMenuSide = $state<SlotSide | null>(null);
  let pickingSide = $state<SlotSide | null>(null);
  let comparing = $state(false);

  let inspectCache = $state<Record<string, InspectCacheEntry>>({});
  let precheckReport = $state<PrecheckReport | null>(null);
  let precheckLoading = $state(false);
  let precheckError = $state<string | null>(null);
  let precheckSeq = 0;

  let unlockPrompt = $state<UnlockPromptState | null>(null);
  let unlockPasswordInput = $state<HTMLInputElement | null>(null);

  const selection = $derived(workspace.diffSelection);
  const left = $derived(selection.left);
  const rightMode = $derived<DiffTargetMode>(selection.rightMode);
  const rightSnapshot = $derived(selection.rightSnapshot);
  const rightLivePath = $derived(selection.rightLivePath);

  const loadedSnapshots = $derived(workspace.loadedSnapshots);
  const loadedById = $derived(
    new Map(loadedSnapshots.map((snap) => [snap.snapshot_id, snap] as const)),
  );
  const loadedByPath = $derived.by(() => {
    const map = new Map<string, LoadedSnapshotSummary>();
    for (const snap of loadedSnapshots) {
      if (snap.source_path) {
        const key = normalizePathKey(snap.source_path);
        if (key) {
          map.set(key, snap);
        }
      }
    }
    return map;
  });

  const recentSnapshots = $derived.by<RecentFileEntry[]>(() => {
    return settings.recentFiles.filter((entry) => {
      if (entry.kind !== "snapshot") {
        return false;
      }
      const key = normalizePathKey(entry.path);
      return !key || !loadedByPath.has(key);
    });
  });

  const recentDirectories = $derived<RecentFileEntry[]>(
    settings.recentFiles.filter((entry) => entry.kind === "directory"),
  );

  const leftLoaded = $derived(
    left?.kind === "loaded" ? (loadedById.get(left.snapshotId) ?? null) : null,
  );
  const rightLoaded = $derived(
    rightSnapshot?.kind === "loaded" ? (loadedById.get(rightSnapshot.snapshotId) ?? null) : null,
  );

  const leftInspect = $derived<InspectCacheEntry | null>(
    left?.kind === "file" ? (inspectCache[normalizePathKey(left.path)] ?? null) : null,
  );
  const rightInspect = $derived<InspectCacheEntry | null>(
    rightSnapshot?.kind === "file"
      ? (inspectCache[normalizePathKey(rightSnapshot.path)] ?? null)
      : null,
  );

  const leftEncrypted = $derived(
    left?.kind === "loaded"
      ? Boolean(leftLoaded?.encrypted)
      : Boolean(leftInspect?.data?.version_info.encrypted || precheckReport?.left.encrypted),
  );

  const rightEncrypted = $derived(
    rightMode === "snapshot"
      ? rightSnapshot?.kind === "loaded"
        ? Boolean(rightLoaded?.encrypted)
        : Boolean(rightInspect?.data?.version_info.encrypted || precheckReport?.right.encrypted)
      : false,
  );

  const hasRightTarget = $derived(
    rightMode === "snapshot" ? rightSnapshot !== null : Boolean(rightLivePath),
  );
  const hasAnySelection = $derived(left !== null || hasRightTarget);
  const canSwap = $derived(
    !comparing && rightMode === "snapshot" && (left !== null || rightSnapshot !== null),
  );
  const canCompare = $derived(!comparing && left !== null && hasRightTarget);

  const isSameSnapshot = $derived.by(() => {
    if (rightMode !== "snapshot" || !left || !rightSnapshot) {
      return false;
    }
    if (left.kind === "loaded" && rightSnapshot.kind === "loaded") {
      return left.snapshotId === rightSnapshot.snapshotId;
    }
    const leftPath = left.kind === "loaded" ? left.sourcePath : left.path;
    const rightPath = rightSnapshot.kind === "loaded" ? rightSnapshot.sourcePath : rightSnapshot.path;
    if (leftPath && rightPath) {
      return normalizePathKey(leftPath) === normalizePathKey(rightPath);
    }
    return false;
  });

  const leftIsDragHovered = $derived(
    !comparing && dragDrop.isDragging && dragDrop.hoveredZoneId === leftZoneId,
  );
  const rightIsDragHovered = $derived(
    !comparing && dragDrop.isDragging && dragDrop.hoveredZoneId === rightZoneId,
  );

  const leftDragVerdict = $derived.by<"idle" | "accept" | "reject">(() => {
    if (!leftIsDragHovered) {
      return "idle";
    }
    const summary = dragDrop.hoverSummary;
    if (summary.total === 0) {
      return "accept";
    }
    return summary.snapshotCount > 0 ? "accept" : "reject";
  });

  const rightDragVerdict = $derived.by<"idle" | "accept" | "reject">(() => {
    if (!rightIsDragHovered) {
      return "idle";
    }
    const summary = dragDrop.hoverSummary;
    if (summary.total === 0) {
      return "accept";
    }
    if (summary.snapshotCount > 0 || summary.directoryCount > 0 || summary.unknownCount > 0) {
      return "accept";
    }
    return "reject";
  });

  const leftDragHint = $derived.by(() => {
    if (leftDragVerdict === "reject") {
      return i18n.t("diff.selector.dropRejected");
    }
    if (dragDrop.hoverSummary.snapshotCount >= 2) {
      return i18n.t("diff.selector.dropPairTitle");
    }
    return i18n.t("diff.selector.dropLeftTitle");
  });

  const rightDragHint = $derived.by(() => {
    if (rightDragVerdict === "reject") {
      return i18n.t("diff.selector.dropRejected");
    }
    const summary = dragDrop.hoverSummary;
    if (summary.snapshotCount >= 2) {
      return i18n.t("diff.selector.dropPairTitle");
    }
    if (summary.directoryCount > 0 && summary.snapshotCount === 0) {
      return i18n.t("diff.selector.dropRightFolderTitle");
    }
    return i18n.t("diff.selector.dropRightSnapshotTitle");
  });

  const precheckWarnings = $derived(precheckReport?.warnings ?? []);

  const statusHint = $derived.by(() => {
    if (comparing) {
      return rightMode === "live"
        ? i18n.t("diff.selector.comparingLive")
        : i18n.t("diff.selector.comparing");
    }
    if (!left && !hasRightTarget) {
      return i18n.t("diff.selector.selectBothHint");
    }
    if (!left) {
      return i18n.t("diff.selector.selectLeftHint");
    }
    if (!hasRightTarget) {
      return rightMode === "live"
        ? i18n.t("diff.selector.selectRightFolderHint")
        : i18n.t("diff.selector.selectRightSnapshotHint");
    }
    if (precheckLoading) {
      return i18n.t("diff.selector.precheckChecking");
    }
    if (isSameSnapshot) {
      return i18n.t("diff.selector.sameSnapshotHint");
    }
    return i18n.t("diff.selector.readyStatus");
  });

  function snapshotDisplayName(snap: LoadedSnapshotSummary): string {
    return snap.source_path ? getBaseName(snap.source_path) : `#${snap.snapshot_id}`;
  }

  function selectionFromLoaded(snap: LoadedSnapshotSummary): DiffSnapshotSelection {
    return {
      kind: "loaded",
      snapshotId: snap.snapshot_id,
      sourcePath: snap.source_path ?? null,
      label: snapshotDisplayName(snap),
    };
  }

  function selectionFromPath(path: string): DiffSnapshotSelection {
    const trimmed = path.trim();
    const loaded = loadedByPath.get(normalizePathKey(trimmed));
    if (loaded) {
      return selectionFromLoaded(loaded);
    }
    return {
      kind: "file",
      path: trimmed,
      label: getBaseName(trimmed),
    };
  }

  function toSnapshotInput(sel: DiffSnapshotSelection): SnapshotInput {
    if (sel.kind === "loaded") {
      return { kind: "loaded", snapshot_id: sel.snapshotId };
    }
    return { kind: "file", path: sel.path };
  }

  function isSameSelection(
    a: DiffSnapshotSelection | null,
    b: DiffSnapshotSelection | null,
  ): boolean {
    if (!a || !b) {
      return false;
    }
    if (a.kind === "loaded" && b.kind === "loaded") {
      return a.snapshotId === b.snapshotId;
    }
    const pathA = a.kind === "loaded" ? a.sourcePath : a.path;
    const pathB = b.kind === "loaded" ? b.sourcePath : b.path;
    return Boolean(pathA && pathB && normalizePathKey(pathA) === normalizePathKey(pathB));
  }

  let destroyed = false;
  onDestroy(() => {
    destroyed = true;
  });

  function ensureInspected(path: string, retryOnError = false): void {
    if (!isTauriRuntime()) {
      return;
    }
    const key = normalizePathKey(path);
    const existing = untrack(() => (key ? inspectCache[key] : undefined));
    if (!key || (existing && (!retryOnError || existing.loading || !existing.error))) {
      return;
    }
    inspectCache = {
      ...untrack(() => inspectCache),
      [key]: { loading: true, data: null, error: null },
    };
    void inspectSnapshot(path)
      .then((data) => {
        if (destroyed) {
          return;
        }
        inspectCache = {
          ...inspectCache,
          [key]: { loading: false, data, error: null },
        };
      })
      .catch((err) => {
        if (destroyed) {
          return;
        }
        inspectCache = {
          ...inspectCache,
          [key]: { loading: false, data: null, error: formatSnapshotError(err) },
        };
      });
  }

  // Inspect on-disk snapshot files automatically when selected, and evict stale transient error
  // entries for deselected paths so re-selecting a path retries cleanly.
  $effect(() => {
    const activeKeys = new Set<string>();
    if (left?.kind === "file") {
      const k = normalizePathKey(left.path);
      if (k) activeKeys.add(k);
      ensureInspected(left.path, true);
    }
    if (rightMode === "snapshot" && rightSnapshot?.kind === "file") {
      const k = normalizePathKey(rightSnapshot.path);
      if (k) activeKeys.add(k);
      ensureInspected(rightSnapshot.path, true);
    }
    const current = untrack(() => inspectCache);
    const staleErrorKeys = Object.keys(current).filter(
      (k) => !activeKeys.has(k) && Boolean(current[k]?.error),
    );
    if (staleErrorKeys.length > 0) {
      const next = { ...current };
      for (const k of staleErrorKeys) {
        delete next[k];
      }
      inspectCache = next;
    }
  });

  // Automatically run fast passwordless precheck whenever both sides are populated.
  $effect(() => {
    const currentLeft = left;
    const currentMode = rightMode;
    const currentRightSnap = rightSnapshot;
    const currentRightLive = rightLivePath;

    const ready =
      currentLeft !== null &&
      (currentMode === "snapshot" ? currentRightSnap !== null : Boolean(currentRightLive));

    if (!ready || !isTauriRuntime()) {
      precheckSeq += 1;
      precheckReport = null;
      precheckLoading = false;
      precheckError = null;
      return;
    }

    const requestId = ++precheckSeq;
    precheckLoading = true;
    precheckError = null;

    const promise =
      currentMode === "snapshot" && currentRightSnap
        ? precheckDiff({
            left: toSnapshotInput(currentLeft),
            right: toSnapshotInput(currentRightSnap),
          })
        : precheckLiveCompare({
            baseline: toSnapshotInput(currentLeft),
            target_path: currentRightLive!,
          });

    void promise
      .then((report) => {
        if (requestId !== precheckSeq) {
          return;
        }
        precheckReport = report;
        precheckLoading = false;
      })
      .catch((err) => {
        if (requestId !== precheckSeq) {
          return;
        }
        precheckReport = null;
        precheckLoading = false;
        precheckError = formatDiffError(err);
      });
  });

  function slotMeta(side: SlotSide) {
    const sel = side === "left" ? left : rightSnapshot;
    if (!sel) {
      return null;
    }
    const loaded = side === "left" ? leftLoaded : rightLoaded;
    const inspected = side === "left" ? leftInspect : rightInspect;
    const preSide = side === "left" ? precheckReport?.left : precheckReport?.right;

    const fullPath = sel.kind === "loaded" ? (loaded?.source_path ?? sel.sourcePath ?? null) : sel.path;
    const algorithm =
      loaded?.algorithm ??
      inspected?.data?.metadata?.meta.algorithm ??
      preSide?.algorithm ??
      null;
    const filesHashed =
      loaded?.files_hashed ??
      inspected?.data?.metadata?.meta.files_hashed ??
      preSide?.files_hashed ??
      null;
    const dateUtc =
      inspected?.data?.metadata?.meta.date_utc ?? preSide?.date_utc ?? loaded?.opened_at_utc ?? null;
    const totalSize =
      loaded?.total_size ?? inspected?.data?.metadata?.meta.total_size ?? null;
    const version =
      loaded?.version ?? inspected?.data?.version_info.version ?? preSide?.format_version ?? null;
    const encrypted = side === "left" ? leftEncrypted : rightEncrypted;
    const os = inspected?.data?.metadata?.meta.os ?? preSide?.os ?? null;

    return {
      label: sel.label,
      fullPath,
      parentDir: fullPath ? getParentDir(fullPath) : null,
      isLoaded: sel.kind === "loaded",
      inspecting: sel.kind === "file" && Boolean(inspected?.loading),
      inspectError: sel.kind === "file" ? (inspected?.error ?? null) : null,
      algorithm,
      algorithmLabel: algorithm
        ? formatAlgorithmName(algorithm, app.info?.capabilities.supported_algorithms)
        : null,
      filesHashed,
      dateUtc,
      totalSize,
      version,
      encrypted,
      os,
    };
  }

  const leftMeta = $derived(slotMeta("left"));
  const rightMeta = $derived(rightMode === "snapshot" ? slotMeta("right") : null);

  function toggleMenu(side: SlotSide) {
    if (comparing) {
      return;
    }
    openMenuSide = openMenuSide === side ? null : side;
  }

  function closeMenu() {
    openMenuSide = null;
  }

  function assignSnapshot(side: SlotSide, sel: DiffSnapshotSelection) {
    if (side === "left") {
      workspace.setDiffLeft(sel);
    } else {
      workspace.setDiffRightSnapshot(sel);
    }
    closeMenu();
  }

  function assignLiveFolder(path: string) {
    workspace.setDiffRightLivePath(path);
    closeMenu();
  }

  function clearSide(side: SlotSide) {
    if (comparing) {
      return;
    }
    if (side === "left") {
      workspace.setDiffLeft(null);
    } else if (rightMode === "snapshot") {
      workspace.setDiffRightSnapshot(null);
    } else {
      workspace.setDiffRightLivePath(null);
    }
    closeMenu();
  }

  async function browseSnapshot(side: SlotSide) {
    if (comparing || pickingSide !== null) {
      return;
    }
    closeMenu();

    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("diff.selector.previewTitle"),
        message: i18n.t("diff.selector.previewMessage"),
      });
      return;
    }

    pickingSide = side;
    try {
      const picked = await pickSnapshotFile({
        title:
          side === "left"
            ? i18n.t("diff.selector.pickDialogLeftTitle")
            : i18n.t("diff.selector.pickDialogRightTitle"),
        default_directory: settings.settings?.default_save_directory ?? undefined,
      });
      if (!picked) {
        return;
      }
      assignSnapshot(side, selectionFromPath(picked));
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.selector.browseErrorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      pickingSide = null;
    }
  }

  async function browseLiveFolder() {
    if (comparing || pickingSide !== null) {
      return;
    }
    closeMenu();

    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("diff.selector.previewTitle"),
        message: i18n.t("diff.selector.previewMessage"),
      });
      return;
    }

    pickingSide = "right";
    try {
      const picked = await pickLiveCompareFolder(
        settings.settings?.default_scan_directory ?? undefined,
        i18n.t("dialogs.pickLiveCompareFolder"),
      );
      if (!picked) {
        return;
      }
      assignLiveFolder(picked);
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.selector.browseErrorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      pickingSide = null;
    }
  }

  function handleSlotDrop(side: SlotSide, entries: ClassifiedPathEntry[]) {
    if (comparing) {
      return;
    }
    const existing = entries.filter((entry) => entry.exists);
    if (existing.length === 0) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("dropzone.missingPathTitle"),
        message: i18n.t("dropzone.missingPathMessage"),
      });
      return;
    }

    const snapshots = existing.filter((entry) => entry.is_snapshot || entry.kind === "snapshot");
    const directories = existing.filter((entry) => entry.kind === "directory");

    // Dropping two snapshots onto either slot conveniently populates both sides at once.
    if (snapshots.length >= 2) {
      workspace.setDiffLeft(selectionFromPath(snapshots[0].path));
      workspace.setDiffRightSnapshot(selectionFromPath(snapshots[1].path));
      closeMenu();
      return;
    }

    if (side === "left") {
      if (snapshots.length === 0) {
        workspace.notify({
          tone: "warning",
          title: i18n.t("dropzone.onlySnapshotsTitle"),
          message: i18n.t("diff.selector.dropOnlySnapshotsWarning"),
        });
        return;
      }
      assignSnapshot("left", selectionFromPath(snapshots[0].path));
      return;
    }

    // Right side accepts either a snapshot (.hashed) or a directory (auto-switches mode).
    if (snapshots.length > 0) {
      assignSnapshot("right", selectionFromPath(snapshots[0].path));
      return;
    }
    if (directories.length > 0) {
      assignLiveFolder(directories[0].path);
      return;
    }
    workspace.notify({
      tone: "warning",
      title: i18n.t("diff.selector.browseErrorTitle"),
      message: i18n.t("diff.selector.dropInvalidRightWarning"),
    });
  }

  function promptUnlockSnapshot(side: SlotSide, path: string): Promise<number | null> {
    return new Promise<number | null>((resolve) => {
      unlockPrompt = {
        side,
        path,
        fileName: getBaseName(path),
        password: "",
        showPassword: false,
        submitting: false,
        error: null,
        resolve,
      };
      void tick().then(() => {
        unlockPasswordInput?.focus();
      });
    });
  }

  function cancelUnlockPrompt() {
    if (!unlockPrompt || unlockPrompt.submitting) {
      return;
    }
    const { resolve } = unlockPrompt;
    unlockPrompt = null;
    resolve(null);
  }

  async function submitUnlockPrompt(event: SubmitEvent) {
    event.preventDefault();
    if (!unlockPrompt || unlockPrompt.submitting) {
      return;
    }
    if (unlockPrompt.password.length === 0) {
      unlockPrompt.error = i18n.t("snapshotOpen.passwordEmpty");
      unlockPasswordInput?.focus();
      return;
    }

    unlockPrompt.submitting = true;
    unlockPrompt.error = null;
    const { side, path, password, resolve } = unlockPrompt;

    try {
      const response = await loadSnapshot({
        path,
        password,
        include_tree: false,
      });
      unlockPrompt = null;

      const upgraded: DiffSnapshotSelection = {
        kind: "loaded",
        snapshotId: response.snapshot_id,
        sourcePath: response.summary.source_path ?? path,
        label: getBaseName(response.summary.source_path ?? path),
      };
      if (side === "left") {
        workspace.setDiffLeft(upgraded);
      } else {
        workspace.setDiffRightSnapshot(upgraded);
      }
      await Promise.all([app.refreshStatus(), settings.reload()]);
      resolve(response.snapshot_id);
    } catch (err) {
      if (unlockPrompt && isBulkHashIpcError(err) && err.kind === "DecryptionFailed") {
        unlockPrompt.submitting = false;
        unlockPrompt.error = i18n.t("snapshotOpen.passwordWrong");
        unlockPasswordInput?.focus();
        unlockPasswordInput?.select();
        return;
      }
      if (unlockPrompt && isBulkHashIpcError(err) && err.kind === "EmptyPassword") {
        unlockPrompt.submitting = false;
        unlockPrompt.error = i18n.t("snapshotOpen.passwordEmpty");
        unlockPasswordInput?.focus();
        return;
      }

      unlockPrompt = null;
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.selector.compareErrorTitle"),
        message: formatIpcError(err),
      });
      resolve(null);
    }
  }

  async function ensureUnlockedInput(
    side: SlotSide,
    sel: DiffSnapshotSelection,
    knownEncrypted: boolean,
  ): Promise<SnapshotInput | null> {
    if (sel.kind === "loaded") {
      return { kind: "loaded", snapshot_id: sel.snapshotId };
    }
    const existingLoaded = loadedByPath.get(normalizePathKey(sel.path));
    if (existingLoaded) {
      const upgraded = selectionFromLoaded(existingLoaded);
      if (side === "left") {
        workspace.setDiffLeft(upgraded);
      } else {
        workspace.setDiffRightSnapshot(upgraded);
      }
      return { kind: "loaded", snapshot_id: existingLoaded.snapshot_id };
    }

    let needsPassword = knownEncrypted;
    if (!needsPassword) {
      try {
        const probe = await inspectSnapshot(sel.path);
        needsPassword = probe.version_info.encrypted;
      } catch {
        // Fall through to compare command which returns the authoritative error.
      }
    }

    if (needsPassword) {
      const snapshotId = await promptUnlockSnapshot(side, sel.path);
      if (snapshotId === null) {
        return null;
      }
      return { kind: "loaded", snapshot_id: snapshotId };
    }

    return { kind: "file", path: sel.path };
  }

  async function handleCompare() {
    if (!canCompare || !left) {
      return;
    }
    closeMenu();

    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("diff.selector.previewTitle"),
        message: i18n.t("diff.selector.previewMessage"),
      });
      return;
    }

    comparing = true;
    try {
      const leftInput = await ensureUnlockedInput("left", left, leftEncrypted);
      if (!leftInput) {
        return;
      }

      let comparison: CompareSnapshotsResponse;

      if (rightMode === "snapshot") {
        if (!rightSnapshot) {
          return;
        }
        const rightInput = await ensureUnlockedInput("right", rightSnapshot, rightEncrypted);
        if (!rightInput) {
          return;
        }
        comparison = await compareSnapshots({
          left: leftInput,
          right: rightInput,
          store_in_session: true,
          include_tree: false,
        });
      } else {
        if (!rightLivePath) {
          return;
        }
        const liveResponse = await compareLiveFolder({
          baseline: leftInput,
          target_path: rightLivePath,
          store_in_session: true,
          include_tree: false,
        });
        comparison = liveResponse.comparison;
      }

      await app.refreshStatus();
      if (comparison.diff_id !== null && comparison.diff_id !== undefined) {
        workspace.selectDiff(comparison.diff_id);
        onCompared?.(comparison.diff_id, comparison);
      }

      const counts = comparison.statistics.files;
      workspace.notify({
        tone: "success",
        title: i18n.t("diff.selector.compareSuccessTitle"),
        message: comparison.is_identical
          ? i18n.t("diff.selector.compareIdenticalMessage")
          : i18n.t("diff.selector.compareSummaryMessage", {
              added: i18n.formatNumber(counts.added),
              modified: i18n.formatNumber(counts.modified),
              removed: i18n.formatNumber(counts.removed),
            }),
      });
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("diff.selector.compareErrorTitle"),
        message: formatDiffError(err),
      });
    } finally {
      comparing = false;
    }
  }

  function handleUnlockBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget) {
      cancelUnlockPrompt();
    }
  }

  onMount(() => {
    const unregisterLeft = dragDrop.registerZone({
      id: leftZoneId,
      accept: "snapshot",
      disabled: () => comparing,
      getElement: () => leftSlotEl,
      onDrop: (entries) => handleSlotDrop("left", entries),
    });

    const unregisterRight = dragDrop.registerZone({
      id: rightZoneId,
      accept: "any",
      disabled: () => comparing,
      getElement: () => rightSlotEl,
      onDrop: (entries) => handleSlotDrop("right", entries),
    });

    const onDocumentPointerDown = (event: PointerEvent) => {
      if (openMenuSide === null) {
        return;
      }
      const target = event.target as Node | null;
      const activeSlotEl = openMenuSide === "left" ? leftSlotEl : rightSlotEl;
      if (activeSlotEl && target && !activeSlotEl.contains(target)) {
        openMenuSide = null;
      }
    };

    document.addEventListener("pointerdown", onDocumentPointerDown);

    const unbindCancel = shortcuts.bind("action.cancel", () => {
      if (unlockPrompt) {
        cancelUnlockPrompt();
        return;
      }
      if (openMenuSide !== null) {
        openMenuSide = null;
        return;
      }
      return false;
    });

    return () => {
      unregisterLeft();
      unregisterRight();
      document.removeEventListener("pointerdown", onDocumentPointerDown);
      unbindCancel();
      if (unlockPrompt) {
        const { resolve } = unlockPrompt;
        unlockPrompt = null;
        resolve(null);
      }
    };
  });
</script>

{#snippet snapshotPickerMenu(side: SlotSide)}
  {@const otherSelection = side === "left" ? rightSnapshot : left}
  {@const currentSelection = side === "left" ? left : rightSnapshot}
  <div class="picker-popover" role="listbox" aria-label={i18n.t("diff.selector.ariaLabel")}>
    <div class="menu-header">
      <button
        type="button"
        class="menu-browse-btn"
        onclick={() => void browseSnapshot(side)}
      >
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
        </svg>
        <span>{i18n.t("diff.selector.menuBrowseSnapshot")}</span>
      </button>
    </div>

    {#if loadedSnapshots.length > 0}
      <div class="menu-section">
        <p class="menu-heading">{i18n.t("diff.selector.menuLoadedHeading")}</p>
        <ul class="menu-list">
          {#each loadedSnapshots as snap (snap.snapshot_id)}
            {@const candidate = selectionFromLoaded(snap)}
            {@const isCurrent = isSameSelection(currentSelection, candidate)}
            {@const isOther = rightMode === "snapshot" && isSameSelection(otherSelection, candidate)}
            <li>
              <button
                type="button"
                class="menu-item"
                class:is-selected={isCurrent}
                role="option"
                aria-selected={isCurrent}
                onclick={() => assignSnapshot(side, candidate)}
              >
                <span class="menu-item-main">
                  <span class="menu-item-title">
                    {snapshotDisplayName(snap)}
                    {#if snap.encrypted}
                      <span class="lock-dot" title={i18n.t("diff.selector.encryptedTag")}>
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                          <rect x="4" y="11" width="16" height="10" rx="2" />
                          <path d="M8 11V7a4 4 0 0 1 8 0v4" />
                        </svg>
                      </span>
                    {/if}
                  </span>
                  <span class="menu-item-sub">
                    {i18n.t("diff.selector.filesCount", {
                      count: i18n.formatNumber(snap.files_hashed),
                    })}
                    {#if snap.algorithm}
                      · <span class="mono">
                        {formatAlgorithmName(
                          snap.algorithm,
                          app.info?.capabilities.supported_algorithms,
                        )}
                      </span>
                    {/if}
                    {#if snap.source_path}
                      · {getParentDir(snap.source_path)}
                    {:else}
                      · {i18n.t("diff.selector.inMemoryOnly")}
                    {/if}
                  </span>
                </span>
                <span class="menu-item-tags">
                  {#if isOther}
                    <Badge tone="neutral">{i18n.t("diff.selector.menuSelectedOtherSide")}</Badge>
                  {/if}
                  <Badge tone="info">{i18n.t("diff.selector.loadedTag")}</Badge>
                </span>
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {/if}

    {#if recentSnapshots.length > 0}
      <div class="menu-section">
        <p class="menu-heading">{i18n.t("diff.selector.menuRecentSnapshotsHeading")}</p>
        <ul class="menu-list">
          {#each recentSnapshots as entry (entry.path)}
            {@const candidate = selectionFromPath(entry.path)}
            {@const isCurrent = isSameSelection(currentSelection, candidate)}
            {@const isOther = rightMode === "snapshot" && isSameSelection(otherSelection, candidate)}
            <li>
              <button
                type="button"
                class="menu-item"
                class:is-selected={isCurrent}
                role="option"
                aria-selected={isCurrent}
                onclick={() => assignSnapshot(side, candidate)}
              >
                <span class="menu-item-main">
                  <span class="menu-item-title">
                    {entry.label ?? getBaseName(entry.path)}
                    {#if entry.encrypted}
                      <span class="lock-dot" title={i18n.t("diff.selector.encryptedTag")}>
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
                          <rect x="4" y="11" width="16" height="10" rx="2" />
                          <path d="M8 11V7a4 4 0 0 1 8 0v4" />
                        </svg>
                      </span>
                    {/if}
                  </span>
                  <span class="menu-item-sub" title={entry.path}>
                    {#if entry.file_count !== null && entry.file_count !== undefined}
                      {i18n.t("diff.selector.filesCount", {
                        count: i18n.formatNumber(entry.file_count),
                      })}
                      ·
                    {/if}
                    {getParentDir(entry.path) || entry.path}
                  </span>
                </span>
                <span class="menu-item-tags">
                  {#if isOther}
                    <Badge tone="neutral">{i18n.t("diff.selector.menuSelectedOtherSide")}</Badge>
                  {/if}
                  <span class="menu-time">{i18n.formatRelativeTime(entry.last_opened_at_utc)}</span>
                </span>
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {/if}

    {#if loadedSnapshots.length === 0 && recentSnapshots.length === 0}
      <p class="menu-empty">{i18n.t("diff.selector.menuEmpty")}</p>
    {/if}
  </div>
{/snippet}

{#snippet folderPickerMenu()}
  <div class="picker-popover" role="listbox" aria-label={i18n.t("diff.selector.pickFolderPlaceholder")}>
    <div class="menu-header">
      <button type="button" class="menu-browse-btn" onclick={() => void browseLiveFolder()}>
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
        </svg>
        <span>{i18n.t("diff.selector.menuBrowseFolder")}</span>
      </button>
    </div>

    {#if recentDirectories.length > 0}
      <div class="menu-section">
        <p class="menu-heading">{i18n.t("diff.selector.menuRecentFoldersHeading")}</p>
        <ul class="menu-list">
          {#each recentDirectories as entry (entry.path)}
            {@const isCurrent =
              Boolean(rightLivePath) &&
              normalizePathKey(rightLivePath!) === normalizePathKey(entry.path)}
            <li>
              <button
                type="button"
                class="menu-item"
                class:is-selected={isCurrent}
                role="option"
                aria-selected={isCurrent}
                onclick={() => assignLiveFolder(entry.path)}
              >
                <span class="menu-item-main">
                  <span class="menu-item-title">{entry.label ?? getBaseName(entry.path)}</span>
                  <span class="menu-item-sub" title={entry.path}>
                    {getParentDir(entry.path) || entry.path}
                  </span>
                </span>
                <span class="menu-item-tags">
                  <span class="menu-time">{i18n.formatRelativeTime(entry.last_opened_at_utc)}</span>
                </span>
              </button>
            </li>
          {/each}
        </ul>
      </div>
    {:else}
      <p class="menu-empty">{i18n.t("diff.selector.menuEmpty")}</p>
    {/if}
  </div>
{/snippet}

<section
  class="selector-shell"
  aria-label={i18n.t("diff.selector.ariaLabel")}
>
  <div class="selector-grid">
    <!-- LEFT SLOT: Before Update (Baseline) -->
    <div
      bind:this={leftSlotEl}
      class="slot-card slot-left"
      class:has-selection={left !== null}
      class:is-menu-open={openMenuSide === "left"}
      class:is-drag-over={leftIsDragHovered && leftDragVerdict === "accept"}
      class:is-drag-rejected={leftIsDragHovered && leftDragVerdict === "reject"}
    >
      <header class="slot-header">
        <div class="slot-role">
          <span class="role-dot role-before" aria-hidden="true"></span>
          <span class="role-title">{i18n.t("diff.selector.beforeBadge")}</span>
          <span class="role-caption">{i18n.t("diff.selector.beforeRole")}</span>
        </div>

        {#if left}
          <button
            type="button"
            class="slot-clear-btn"
            title={i18n.t("diff.selector.clearSide")}
            aria-label={i18n.t("diff.selector.clearSide")}
            disabled={comparing}
            onclick={() => clearSide("left")}
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
              <line x1="18" x2="6" y1="6" y2="18" />
              <line x1="6" x2="18" y1="6" y2="18" />
            </svg>
          </button>
        {/if}
      </header>

      {#if leftMeta}
        <div class="slot-selected">
          <button
            type="button"
            class="slot-trigger is-filled"
            disabled={comparing}
            aria-expanded={openMenuSide === "left"}
            aria-haspopup="listbox"
            onclick={() => toggleMenu("left")}
          >
            <span class="slot-icon" class:is-locked={leftMeta.encrypted} aria-hidden="true">
              {#if leftMeta.encrypted}
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <rect x="4" y="11" width="16" height="10" rx="2" />
                  <path d="M8 11V7a4 4 0 0 1 8 0v4" />
                </svg>
              {:else}
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
                  <polyline points="14 2 14 8 20 8" />
                  <path d="M9 15h6" />
                  <path d="M9 12h3" />
                </svg>
              {/if}
            </span>

            <span class="slot-copy">
              <span class="slot-name" title={leftMeta.fullPath ?? leftMeta.label}>
                {leftMeta.label}
              </span>
              <span class="slot-path" title={leftMeta.fullPath ?? undefined}>
                {leftMeta.parentDir ?? i18n.t("diff.selector.inMemoryOnly")}
              </span>
            </span>

            <span class="chevron" class:is-open={openMenuSide === "left"} aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="6 9 12 15 18 9" />
              </svg>
            </span>
          </button>

          <div class="slot-meta-row">
            <Badge tone={leftMeta.isLoaded ? "info" : "neutral"}>
              {leftMeta.isLoaded
                ? i18n.t("diff.selector.loadedTag")
                : i18n.t("diff.selector.onDiskTag")}
            </Badge>
            {#if leftMeta.encrypted}
              <Badge tone="warning">{i18n.t("diff.selector.encryptedTag")}</Badge>
            {/if}
            {#if leftMeta.inspecting}
              <span class="meta-chip">{i18n.t("diff.selector.inspecting")}</span>
            {:else if leftMeta.inspectError}
              <span class="meta-chip is-error" title={leftMeta.inspectError}>
                {i18n.t("diff.selector.inspectError")}
              </span>
            {:else}
              {#if leftMeta.algorithmLabel}
                <span class="meta-chip mono">{leftMeta.algorithmLabel}</span>
              {/if}
              {#if leftMeta.filesHashed !== null}
                <span class="meta-chip">
                  {i18n.t("diff.selector.filesCount", {
                    count: i18n.formatNumber(leftMeta.filesHashed),
                  })}
                </span>
              {/if}
              {#if leftMeta.totalSize !== null}
                <span class="meta-chip mono">{i18n.formatBytes(leftMeta.totalSize)}</span>
              {/if}
              {#if leftMeta.dateUtc}
                <span class="meta-chip">
                  {i18n.formatDateTime(leftMeta.dateUtc, {
                    dateStyle: "medium",
                    timeStyle: "short",
                  })}
                </span>
              {/if}
            {/if}
          </div>
        </div>
      {:else}
        <div class="slot-empty">
          <button
            type="button"
            class="slot-trigger is-empty"
            disabled={comparing}
            aria-expanded={openMenuSide === "left"}
            aria-haspopup="listbox"
            onclick={() => toggleMenu("left")}
          >
            <span class="slot-icon is-empty" aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
                <polyline points="14 2 14 8 20 8" />
                <line x1="12" x2="12" y1="11" y2="17" />
                <line x1="9" x2="15" y1="14" y2="14" />
              </svg>
            </span>
            <span class="slot-copy">
              <span class="slot-placeholder">{i18n.t("diff.selector.pickSnapshotPlaceholder")}</span>
              <span class="slot-hint">{i18n.t("diff.selector.pickSnapshotHint")}</span>
            </span>
            <span class="chevron" class:is-open={openMenuSide === "left"} aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="6 9 12 15 18 9" />
              </svg>
            </span>
          </button>
        </div>
      {/if}

      {#if leftIsDragHovered}
        <div
          class="slot-drop-overlay"
          class:is-rejected={leftDragVerdict === "reject"}
          aria-live="polite"
        >
          <span>{leftDragHint}</span>
        </div>
      {/if}

      {#if openMenuSide === "left"}
        {@render snapshotPickerMenu("left")}
      {/if}
    </div>

    <!-- CENTER BRIDGE: Swap / Direction -->
    <div class="bridge-column">
      {#if rightMode === "snapshot"}
        <button
          type="button"
          class="swap-btn"
          title={i18n.t("diff.selector.swapHint")}
          aria-label={i18n.t("diff.selector.swap")}
          disabled={!canSwap}
          onclick={() => workspace.swapDiffSnapshots()}
        >
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
            <path d="m17 3 4 4-4 4" />
            <path d="M3 7h18" />
            <path d="m7 21-4-4 4-4" />
            <path d="M21 17H3" />
          </svg>
        </button>
      {:else}
        <span class="direction-indicator" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
            <path d="M5 12h14" />
            <path d="m13 6 6 6-6 6" />
          </svg>
        </span>
      {/if}
    </div>

    <!-- RIGHT SLOT: After Update (Target Snapshot or Live Folder) -->
    <div
      bind:this={rightSlotEl}
      class="slot-card slot-right"
      class:has-selection={hasRightTarget}
      class:is-menu-open={openMenuSide === "right"}
      class:is-drag-over={rightIsDragHovered && rightDragVerdict === "accept"}
      class:is-drag-rejected={rightIsDragHovered && rightDragVerdict === "reject"}
    >
      <header class="slot-header">
        <div class="slot-role">
          <span class="role-dot role-after" aria-hidden="true"></span>
          <span class="role-title">{i18n.t("diff.selector.afterBadge")}</span>
          <span class="role-caption">{i18n.t("diff.selector.afterRole")}</span>
        </div>

        <div class="slot-header-controls">
          <div class="mode-switch" role="tablist" aria-label={i18n.t("diff.selector.afterBadge")}>
            <button
              type="button"
              role="tab"
              class="mode-btn"
              class:is-active={rightMode === "snapshot"}
              aria-selected={rightMode === "snapshot"}
              disabled={comparing}
              onclick={() => {
                workspace.setDiffRightMode("snapshot");
                closeMenu();
              }}
            >
              {i18n.t("diff.selector.modeSnapshot")}
            </button>
            <button
              type="button"
              role="tab"
              class="mode-btn"
              class:is-active={rightMode === "live"}
              aria-selected={rightMode === "live"}
              disabled={comparing}
              onclick={() => {
                workspace.setDiffRightMode("live");
                closeMenu();
              }}
            >
              {i18n.t("diff.selector.modeLive")}
            </button>
          </div>

          {#if hasRightTarget}
            <button
              type="button"
              class="slot-clear-btn"
              title={i18n.t("diff.selector.clearSide")}
              aria-label={i18n.t("diff.selector.clearSide")}
              disabled={comparing}
              onclick={() => clearSide("right")}
            >
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <line x1="18" x2="6" y1="6" y2="18" />
                <line x1="6" x2="18" y1="6" y2="18" />
              </svg>
            </button>
          {/if}
        </div>
      </header>

      {#if rightMode === "snapshot"}
        {#if rightMeta}
          <div class="slot-selected">
            <button
              type="button"
              class="slot-trigger is-filled"
              disabled={comparing}
              aria-expanded={openMenuSide === "right"}
              aria-haspopup="listbox"
              onclick={() => toggleMenu("right")}
            >
              <span class="slot-icon" class:is-locked={rightMeta.encrypted} aria-hidden="true">
                {#if rightMeta.encrypted}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                    <rect x="4" y="11" width="16" height="10" rx="2" />
                    <path d="M8 11V7a4 4 0 0 1 8 0v4" />
                  </svg>
                {:else}
                  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                    <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
                    <polyline points="14 2 14 8 20 8" />
                    <path d="M9 15h6" />
                    <path d="M9 12h3" />
                  </svg>
                {/if}
              </span>

              <span class="slot-copy">
                <span class="slot-name" title={rightMeta.fullPath ?? rightMeta.label}>
                  {rightMeta.label}
                </span>
                <span class="slot-path" title={rightMeta.fullPath ?? undefined}>
                  {rightMeta.parentDir ?? i18n.t("diff.selector.inMemoryOnly")}
                </span>
              </span>

              <span class="chevron" class:is-open={openMenuSide === "right"} aria-hidden="true">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="6 9 12 15 18 9" />
                </svg>
              </span>
            </button>

            <div class="slot-meta-row">
              <Badge tone={rightMeta.isLoaded ? "info" : "neutral"}>
                {rightMeta.isLoaded
                  ? i18n.t("diff.selector.loadedTag")
                  : i18n.t("diff.selector.onDiskTag")}
              </Badge>
              {#if rightMeta.encrypted}
                <Badge tone="warning">{i18n.t("diff.selector.encryptedTag")}</Badge>
              {/if}
              {#if rightMeta.inspecting}
                <span class="meta-chip">{i18n.t("diff.selector.inspecting")}</span>
              {:else if rightMeta.inspectError}
                <span class="meta-chip is-error" title={rightMeta.inspectError}>
                  {i18n.t("diff.selector.inspectError")}
                </span>
              {:else}
                {#if rightMeta.algorithmLabel}
                  <span class="meta-chip mono">{rightMeta.algorithmLabel}</span>
                {/if}
                {#if rightMeta.filesHashed !== null}
                  <span class="meta-chip">
                    {i18n.t("diff.selector.filesCount", {
                      count: i18n.formatNumber(rightMeta.filesHashed),
                    })}
                  </span>
                {/if}
                {#if rightMeta.totalSize !== null}
                  <span class="meta-chip mono">{i18n.formatBytes(rightMeta.totalSize)}</span>
                {/if}
                {#if rightMeta.dateUtc}
                  <span class="meta-chip">
                    {i18n.formatDateTime(rightMeta.dateUtc, {
                      dateStyle: "medium",
                      timeStyle: "short",
                    })}
                  </span>
                {/if}
              {/if}
            </div>
          </div>
        {:else}
          <div class="slot-empty">
            <button
              type="button"
              class="slot-trigger is-empty"
              disabled={comparing}
              aria-expanded={openMenuSide === "right"}
              aria-haspopup="listbox"
              onclick={() => toggleMenu("right")}
            >
              <span class="slot-icon is-empty" aria-hidden="true">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
                  <polyline points="14 2 14 8 20 8" />
                  <line x1="12" x2="12" y1="11" y2="17" />
                  <line x1="9" x2="15" y1="14" y2="14" />
                </svg>
              </span>
              <span class="slot-copy">
                <span class="slot-placeholder">
                  {i18n.t("diff.selector.pickSnapshotPlaceholder")}
                </span>
                <span class="slot-hint">{i18n.t("diff.selector.pickSnapshotHint")}</span>
              </span>
              <span class="chevron" class:is-open={openMenuSide === "right"} aria-hidden="true">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                  <polyline points="6 9 12 15 18 9" />
                </svg>
              </span>
            </button>
          </div>
        {/if}
      {:else if rightLivePath}
        <div class="slot-selected">
          <button
            type="button"
            class="slot-trigger is-filled"
            disabled={comparing}
            aria-expanded={openMenuSide === "right"}
            aria-haspopup="listbox"
            onclick={() => toggleMenu("right")}
          >
            <span class="slot-icon is-live" aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
              </svg>
            </span>

            <span class="slot-copy">
              <span class="slot-name" title={rightLivePath}>
                {getBaseName(rightLivePath)}
              </span>
              <span class="slot-path" title={rightLivePath}>
                {getParentDir(rightLivePath) || rightLivePath}
              </span>
            </span>

            <span class="chevron" class:is-open={openMenuSide === "right"} aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="6 9 12 15 18 9" />
              </svg>
            </span>
          </button>

          <div class="slot-meta-row">
            <Badge tone="info" dot>{i18n.t("diff.selector.liveFolderTag")}</Badge>
            {#if precheckReport?.right.os}
              <span class="meta-chip">{precheckReport.right.os}</span>
            {/if}
          </div>
        </div>
      {:else}
        <div class="slot-empty">
          <button
            type="button"
            class="slot-trigger is-empty"
            disabled={comparing}
            aria-expanded={openMenuSide === "right"}
            aria-haspopup="listbox"
            onclick={() => toggleMenu("right")}
          >
            <span class="slot-icon is-empty" aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" />
              </svg>
            </span>
            <span class="slot-copy">
              <span class="slot-placeholder">{i18n.t("diff.selector.pickFolderPlaceholder")}</span>
              <span class="slot-hint">{i18n.t("diff.selector.pickFolderHint")}</span>
            </span>
            <span class="chevron" class:is-open={openMenuSide === "right"} aria-hidden="true">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="6 9 12 15 18 9" />
              </svg>
            </span>
          </button>
        </div>
      {/if}

      {#if rightIsDragHovered}
        <div
          class="slot-drop-overlay"
          class:is-rejected={rightDragVerdict === "reject"}
          aria-live="polite"
        >
          <span>{rightDragHint}</span>
        </div>
      {/if}

      {#if openMenuSide === "right"}
        {#if rightMode === "snapshot"}
          {@render snapshotPickerMenu("right")}
        {:else}
          {@render folderPickerMenu()}
        {/if}
      {/if}
    </div>
  </div>

  <!-- Compatibility Precheck Strip -->
  {#if precheckError}
    <div class="precheck-strip tone-danger" role="alert">
      <span class="precheck-dot" aria-hidden="true"></span>
      <span class="precheck-text">{precheckError}</span>
    </div>
  {:else if precheckWarnings.length > 0}
    <div class="precheck-list" role="status" aria-live="polite">
      {#each precheckWarnings as warning, index (`${warning.code}-${index}`)}
        <div class="precheck-strip tone-{warning.severity === 'critical' ? 'danger' : warning.severity}">
          <span class="precheck-dot" aria-hidden="true"></span>
          <span class="precheck-text">{warning.message}</span>
          {#if warning.code === "reversed_chronological_order" && rightMode === "snapshot"}
            <Button
              variant="ghost"
              size="sm"
              disabled={!canSwap}
              onclick={() => workspace.swapDiffSnapshots()}
            >
              {i18n.t("diff.selector.precheckSwapAction")}
            </Button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  <!-- Action Footer Bar -->
  <footer class="selector-footer">
    <div class="footer-status">
      <span
        class="status-dot"
        class:is-ready={canCompare && !precheckLoading && !precheckError}
        class:is-busy={comparing || precheckLoading}
        class:is-warn={Boolean(precheckError) || (precheckReport?.critical_count ?? 0) > 0}
        aria-hidden="true"
      ></span>
      <span class="status-text">{statusHint}</span>
      {#if precheckReport && precheckWarnings.length > 0}
        {#if precheckReport.critical_count > 0}
          <Badge tone="danger">
            {i18n.t("diff.selector.precheckCritical", {
              count: i18n.formatNumber(precheckReport.critical_count),
            })}
          </Badge>
        {:else}
          <Badge tone="warning">
            {i18n.t("diff.selector.precheckWarnings", {
              count: i18n.formatNumber(precheckWarnings.length),
            })}
          </Badge>
        {/if}
      {/if}
    </div>

    <div class="footer-actions">
      {#if hasAnySelection}
        <Button
          variant="ghost"
          size="sm"
          disabled={comparing}
          onclick={() => {
            workspace.clearDiffSelection();
            closeMenu();
          }}
        >
          {i18n.t("diff.selector.clearAll")}
        </Button>
      {/if}

      <Button
        variant="primary"
        size="md"
        loading={comparing}
        disabled={!canCompare}
        onclick={() => void handleCompare()}
      >
        {#if comparing}
          {rightMode === "live"
            ? i18n.t("diff.selector.comparingLive")
            : i18n.t("diff.selector.comparing")}
        {:else}
          {rightMode === "live"
            ? i18n.t("diff.selector.compareLive")
            : i18n.t("diff.selector.compare")}
        {/if}
      </Button>
    </div>
  </footer>
</section>

<!-- Encrypted Snapshot Unlock Modal -->
{#if unlockPrompt}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" onclick={handleUnlockBackdropClick}>
    <div
      class="modal-surface"
      role="dialog"
      aria-modal="true"
      aria-labelledby="diff-unlock-title"
      aria-describedby="diff-unlock-desc"
    >
      <div class="modal-header">
        <span class="modal-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <rect x="4" y="11" width="16" height="10" rx="2" />
            <path d="M8 11V7a4 4 0 0 1 8 0v4" />
          </svg>
        </span>
        <div class="modal-heading">
          <h2 id="diff-unlock-title" class="modal-title">
            {i18n.t("diff.selector.unlockTitle")}
          </h2>
          <p id="diff-unlock-desc" class="modal-subtitle" title={unlockPrompt.path}>
            {i18n.t("diff.selector.unlockDescription", {
              name: unlockPrompt.fileName,
              side:
                unlockPrompt.side === "left"
                  ? i18n.t("diff.selector.beforeBadge")
                  : i18n.t("diff.selector.afterBadge"),
            })}
          </p>
        </div>
      </div>

      <form class="modal-form" onsubmit={submitUnlockPrompt}>
        <label class="field-label" for="diff-unlock-password">
          {i18n.t("snapshotOpen.passwordLabel")}
        </label>
        <div class="input-group">
          <input
            bind:this={unlockPasswordInput}
            id="diff-unlock-password"
            class="password-input"
            type={unlockPrompt.showPassword ? "text" : "password"}
            autocomplete="current-password"
            placeholder={i18n.t("snapshotOpen.passwordPlaceholder")}
            disabled={unlockPrompt.submitting}
            bind:value={unlockPrompt.password}
          />
          <button
            type="button"
            class="visibility-btn"
            aria-label={unlockPrompt.showPassword
              ? i18n.t("snapshotOpen.hidePassword")
              : i18n.t("snapshotOpen.showPassword")}
            disabled={unlockPrompt.submitting}
            onclick={() => {
              if (unlockPrompt) {
                unlockPrompt.showPassword = !unlockPrompt.showPassword;
              }
            }}
          >
            {#if unlockPrompt.showPassword}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M9.88 9.88a3 3 0 1 0 4.24 4.24" />
                <path d="M10.73 5.08A10.43 10.43 0 0 1 12 5c7 0 10 7 10 7a13.16 13.16 0 0 1-1.67 2.68" />
                <path d="M6.61 6.61A13.526 13.526 0 0 0 2 12s3 7 10 7a9.74 9.74 0 0 0 5.39-1.61" />
                <line x1="2" x2="22" y1="2" y2="22" />
              </svg>
            {:else}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="M2 12s3-7 10-7 10 7 10 7-3 7-10 7-10-7-10-7Z" />
                <circle cx="12" cy="12" r="3" />
              </svg>
            {/if}
          </button>
        </div>

        {#if unlockPrompt.error}
          <p class="error-text" role="alert">{unlockPrompt.error}</p>
        {/if}

        <div class="modal-actions">
          <Button variant="ghost" disabled={unlockPrompt.submitting} onclick={cancelUnlockPrompt}>
            {i18n.t("common.cancel")}
          </Button>
          <Button type="submit" variant="primary" loading={unlockPrompt.submitting}>
            {i18n.t("diff.selector.unlockAction")}
          </Button>
        </div>
      </form>
    </div>
  </div>
{/if}

<style>
  .selector-shell {
    background-color: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-xs);
    padding: var(--space-4);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .selector-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: stretch;
    gap: var(--space-3);
  }

  /* ---- Individual Slot Card ---- */
  .slot-card {
    position: relative;
    min-width: 0;
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-md);
    border: 1px dashed var(--border-default);
    background-color: var(--bg-subtle);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .slot-card.has-selection {
    border-style: solid;
    border-color: var(--border-subtle);
    background-color: var(--bg-elevated);
  }

  .slot-card.is-menu-open {
    border-style: solid;
    border-color: var(--accent-border);
    z-index: 25;
  }

  .slot-card.is-drag-over {
    border-style: solid;
    border-color: var(--accent);
    box-shadow: var(--shadow-sm);
  }

  .slot-card.is-drag-rejected {
    border-style: solid;
    border-color: var(--tone-warning);
  }

  .slot-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-height: 24px;
  }

  .slot-role {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
  }

  .role-dot {
    width: 8px;
    height: 8px;
    border-radius: var(--radius-full);
    flex-shrink: 0;
  }

  .role-before {
    background-color: var(--tone-info);
  }

  .role-after {
    background-color: var(--accent);
  }

  .role-title {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-primary);
    letter-spacing: -0.01em;
    white-space: nowrap;
  }

  .role-caption {
    font-size: 0.6875rem;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .slot-header-controls {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .mode-switch {
    display: inline-flex;
    align-items: center;
    padding: 2px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .slot-card:not(.has-selection) .mode-switch {
    background-color: var(--bg-surface);
  }

  .mode-btn {
    height: 22px;
    padding: 0 8px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--text-muted);
    font-size: 0.6875rem;
    font-weight: 500;
    line-height: 1;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .mode-btn:hover:not(:disabled):not(.is-active) {
    color: var(--text-primary);
  }

  .mode-btn.is-active {
    background-color: var(--bg-elevated);
    color: var(--text-primary);
    box-shadow: var(--shadow-xs);
  }

  .slot-clear-btn {
    width: 24px;
    height: 24px;
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .slot-clear-btn:hover:not(:disabled) {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .slot-clear-btn svg {
    width: 14px;
    height: 14px;
  }

  /* ---- Slot Trigger & Content ---- */
  .slot-selected,
  .slot-empty {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    min-width: 0;
  }

  .slot-empty {
    flex-direction: row;
    align-items: center;
    gap: var(--space-2);
  }

  .slot-trigger {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    text-align: left;
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast);
  }

  .slot-trigger:hover:not(:disabled) {
    border-color: var(--border-strong);
    background-color: var(--bg-hover);
  }

  .slot-trigger:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .slot-icon {
    width: 34px;
    height: 34px;
    border-radius: var(--radius-sm);
    background-color: var(--accent-soft);
    color: var(--accent-text);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .slot-icon.is-empty {
    background-color: var(--bg-subtle);
    color: var(--text-muted);
  }

  .slot-icon.is-locked {
    background-color: var(--tone-warning-bg);
    color: var(--tone-warning);
  }

  .slot-icon.is-live {
    background-color: var(--tone-info-bg);
    color: var(--tone-info);
  }

  .slot-icon svg {
    width: 17px;
    height: 17px;
  }

  .slot-copy {
    flex: 1 1 auto;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .slot-name,
  .slot-placeholder {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .slot-placeholder {
    font-weight: 500;
    color: var(--text-secondary);
  }

  .slot-path,
  .slot-hint {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .chevron {
    width: 18px;
    height: 18px;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    transition: transform var(--transition-fast);
  }

  .chevron.is-open {
    transform: rotate(180deg);
  }

  .chevron svg {
    width: 15px;
    height: 15px;
  }

  .slot-meta-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    min-height: 22px;
  }

  .meta-chip {
    font-size: var(--text-xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .meta-chip.is-error {
    color: var(--tone-danger);
  }

  /* ---- Slot Drag Overlay (Frosted Glass) ---- */
  .slot-drop-overlay {
    position: absolute;
    inset: 0;
    z-index: 15;
    border-radius: var(--radius-md);
    background-color: color-mix(in srgb, var(--accent-soft) 72%, var(--bg-glass-elevated));
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-3);
    text-align: center;
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--accent-text);
    pointer-events: none;
  }

  .slot-drop-overlay.is-rejected {
    background-color: color-mix(in srgb, var(--tone-warning-bg) 82%, var(--bg-glass-elevated));
    color: var(--tone-warning);
  }

  /* ---- Center Swap / Direction Bridge ---- */
  .bridge-column {
    display: flex;
    align-items: center;
    justify-content: center;
  }

  .swap-btn,
  .direction-indicator {
    width: 36px;
    height: 36px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    box-shadow: var(--shadow-xs);
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast),
      transform var(--transition-fast);
  }

  .swap-btn:hover:not(:disabled) {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
    color: var(--accent-text);
    transform: scale(1.04);
  }

  .swap-btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .swap-btn svg,
  .direction-indicator svg {
    width: 16px;
    height: 16px;
  }

  .direction-indicator {
    background-color: var(--bg-subtle);
    border-color: var(--border-subtle);
    color: var(--text-muted);
    box-shadow: none;
  }

  /* ---- Frosted-Glass Picker Popover ---- */
  .picker-popover {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    right: 0;
    z-index: 35;
    max-height: 320px;
    overflow-y: auto;
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-glass);
    background-color: var(--bg-glass-elevated);
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    box-shadow: var(--shadow-md);
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    animation: popover-in 130ms cubic-bezier(0.2, 0, 0, 1);
  }

  .menu-section {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .menu-heading {
    padding: 4px var(--space-2);
    font-size: 0.6875rem;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-muted);
  }

  .menu-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .menu-item {
    width: 100%;
    padding: var(--space-2) var(--space-2);
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    text-align: left;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast);
  }

  .menu-item:hover {
    background-color: var(--bg-hover);
  }

  .menu-item.is-selected {
    background-color: var(--accent-soft);
    border-color: var(--accent-border);
  }

  .menu-item-main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .menu-item-title {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .lock-dot {
    color: var(--tone-warning);
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }

  .lock-dot svg {
    width: 12px;
    height: 12px;
  }

  .menu-item-sub {
    font-size: var(--text-xs);
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .menu-item-tags {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .menu-time {
    font-size: var(--text-xs);
    color: var(--text-muted);
    white-space: nowrap;
  }

  .menu-empty {
    padding: var(--space-3) var(--space-2);
    font-size: var(--text-xs);
    color: var(--text-muted);
    text-align: center;
  }

  .menu-header {
    border-bottom: 1px solid var(--border-subtle);
    padding-bottom: var(--space-2);
  }

  .menu-browse-btn {
    width: 100%;
    padding: var(--space-2) var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--accent-text);
    font-size: var(--text-xs);
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    transition: background-color var(--transition-fast);
  }

  .menu-browse-btn:hover {
    background-color: var(--accent-soft);
  }

  .menu-browse-btn svg {
    width: 15px;
    height: 15px;
  }

  /* ---- Precheck Strip ---- */
  .precheck-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .precheck-strip {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    font-size: var(--text-xs);
    line-height: 1.4;
  }

  .precheck-strip.tone-info {
    background-color: var(--tone-info-bg);
    border-color: var(--tone-info-border);
    color: var(--tone-info);
  }

  .precheck-strip.tone-warning {
    background-color: var(--tone-warning-bg);
    border-color: var(--tone-warning-border);
    color: var(--tone-warning);
  }

  .precheck-strip.tone-danger {
    background-color: var(--tone-danger-bg);
    border-color: var(--tone-danger-border);
    color: var(--tone-danger);
  }

  .precheck-dot {
    width: 6px;
    height: 6px;
    border-radius: var(--radius-full);
    background-color: currentColor;
    flex-shrink: 0;
  }

  .precheck-text {
    flex: 1 1 auto;
    min-width: 0;
  }

  /* ---- Footer Action Bar ---- */
  .selector-footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-3);
    padding-top: var(--space-2);
    border-top: 1px solid var(--border-subtle);
  }

  .footer-status {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    min-width: 0;
  }

  .status-dot {
    width: 7px;
    height: 7px;
    border-radius: var(--radius-full);
    background-color: var(--border-strong);
    flex-shrink: 0;
  }

  .status-dot.is-ready {
    background-color: var(--tone-success);
  }

  .status-dot.is-busy {
    background-color: var(--accent);
  }

  .status-dot.is-warn {
    background-color: var(--tone-danger);
  }

  .status-text {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .footer-actions {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  /* ---- Frosted-Glass Unlock Modal ---- */
  .modal-backdrop {
    position: fixed;
    inset: var(--active-titlebar-height, 0px) 0 0 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: color-mix(in srgb, var(--bg-canvas) 54%, transparent);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
  }

  .modal-surface {
    width: 100%;
    max-width: 420px;
    padding: var(--space-6);
    border-radius: var(--radius-lg);
    border: 1px solid var(--border-glass);
    background-color: var(--bg-glass-elevated);
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    box-shadow: var(--shadow-md);
    display: flex;
    flex-direction: column;
    gap: var(--space-5);
  }

  .modal-header {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
  }

  .modal-icon {
    width: 38px;
    height: 38px;
    border-radius: var(--radius-md);
    background-color: var(--tone-warning-bg);
    color: var(--tone-warning);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .modal-icon svg {
    width: 18px;
    height: 18px;
  }

  .modal-heading {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .modal-title {
    font-size: var(--text-md);
    font-weight: 600;
    color: var(--text-primary);
  }

  .modal-subtitle {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .modal-form {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .field-label {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-secondary);
  }

  .input-group {
    position: relative;
    display: flex;
    align-items: center;
  }

  .password-input {
    width: 100%;
    height: 38px;
    padding: 0 38px 0 var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-primary);
    font-size: var(--text-sm);
    transition: border-color var(--transition-fast);
  }

  .password-input:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .visibility-btn {
    position: absolute;
    right: 6px;
    width: 28px;
    height: 28px;
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-muted);
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }

  .visibility-btn:hover:not(:disabled) {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .visibility-btn svg {
    width: 16px;
    height: 16px;
  }

  .error-text {
    font-size: var(--text-xs);
    color: var(--tone-danger);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    background-color: var(--tone-danger-bg);
    border: 1px solid var(--tone-danger-border);
  }

  .modal-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
    margin-top: var(--space-1);
  }

  @keyframes popover-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
    to {
      opacity: 1;
      transform: translateY(0);
    }
  }

  @media (max-width: 820px) {
    .selector-grid {
      grid-template-columns: minmax(0, 1fr);
    }

    .bridge-column {
      margin: -2px 0;
    }

    .swap-btn svg,
    .direction-indicator svg {
      transform: rotate(90deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .picker-popover {
      animation: none;
    }

    .swap-btn:hover:not(:disabled) {
      transform: none;
    }
  }
</style>
