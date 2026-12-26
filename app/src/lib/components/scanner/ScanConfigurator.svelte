<script lang="ts">
  import {
    formatDialogError,
    isTauriRuntime,
    pickIgnoreFile,
    pickSaveSnapshotFile,
    pickSnapshotOutputFolder,
  } from "../../api";
  import type { TranslationKey } from "../../i18n";
  import {
    FALLBACK_ALGORITHMS,
    FALLBACK_COMPRESSION_PRESETS,
    clampCompressionLevel,
    getAppStores,
    type HiddenFilterPreset,
    type ScanSaveMode,
  } from "../../stores";
  import type { HashAlgorithm, KdfPreset } from "../../types";
  import { getBaseName, getParentDir } from "../../utils/paths";
  import { Badge, Button, Card } from "../ui";

  interface Props {
    disabled?: boolean;
  }

  let { disabled = false }: Props = $props();

  const { app, i18n, scanConfig, settings, workspace } = getAppStores();

  let patternDraft = $state("");
  let showPassword = $state(false);
  let pickingOutput = $state(false);
  let pickingIgnore = $state(false);

  const target = $derived(workspace.stagedScanTarget);
  const isSingleFileMode = $derived(target?.kind === "file");

  const algorithms = $derived(
    app.info?.capabilities.supported_algorithms.length
      ? app.info.capabilities.supported_algorithms
      : FALLBACK_ALGORITHMS,
  );

  const compressionPresets = $derived(
    app.info?.capabilities.compression_presets.length
      ? app.info.capabilities.compression_presets
      : FALLBACK_COMPRESSION_PRESETS,
  );

  const defaultRayonThreads = $derived(
    Math.max(1, app.info?.platform.default_rayon_threads ?? 4),
  );

  const maxThreads = $derived(
    Math.max(
      defaultRayonThreads,
      app.info?.platform.available_parallelism ?? defaultRayonThreads,
      1,
    ),
  );

  const selectedAlgorithmDescKey = $derived(
    `scanner.config.algorithm.desc.${scanConfig.algorithm}` as TranslationKey,
  );

  const activeHiddenPreset = $derived.by<HiddenFilterPreset | null>(() => {
    const { excludeDotfiles, excludeOsHidden, excludeSystemFiles } = scanConfig;
    if (!excludeDotfiles && !excludeOsHidden && !excludeSystemFiles) {
      return "include_all";
    }
    if (excludeDotfiles && excludeOsHidden && !excludeSystemFiles) {
      return "exclude_hidden";
    }
    if (excludeDotfiles && excludeOsHidden && excludeSystemFiles) {
      return "exclude_all";
    }
    return null;
  });

  const controlsDisabled = $derived(disabled || scanConfig.isSubmitting);

  const kdfOptions: readonly {
    id: KdfPreset;
    labelKey: TranslationKey;
    hintKey: TranslationKey;
  }[] = [
    {
      id: "interactive",
      labelKey: "scanner.config.output.kdf.interactive",
      hintKey: "scanner.config.output.kdf.interactiveHint",
    },
    {
      id: "standard",
      labelKey: "scanner.config.output.kdf.standard",
      hintKey: "scanner.config.output.kdf.standardHint",
    },
    {
      id: "high",
      labelKey: "scanner.config.output.kdf.high",
      hintKey: "scanner.config.output.kdf.highHint",
    },
  ];

  function algorithmBadge(algo: {
    id: HashAlgorithm;
    cryptographic: boolean;
    is_default: boolean;
  }): { label: string; tone: "info" | "success" | "warning" | "neutral" } {
    if (algo.is_default) {
      return { label: i18n.t("scanner.config.algorithm.badgeRecommended"), tone: "info" };
    }
    if (algo.id === "Md5") {
      return { label: i18n.t("scanner.config.algorithm.badgeLegacy"), tone: "warning" };
    }
    if (algo.cryptographic) {
      return { label: i18n.t("scanner.config.algorithm.badgeCrypto"), tone: "success" };
    }
    return { label: i18n.t("scanner.config.algorithm.badgeFast"), tone: "neutral" };
  }

  function compressionPresetLabel(preset: string): string {
    const key = `scanner.config.output.compression.${preset}` as TranslationKey;
    return i18n.t(key);
  }

  function selectSaveMode(mode: ScanSaveMode) {
    scanConfig.saveMode = mode;
    scanConfig.lastError = null;
    if (mode === "folder" && !scanConfig.saveFolderPath.trim()) {
      const defaultDir = settings.settings?.default_save_directory?.trim();
      if (defaultDir) {
        scanConfig.saveFolderPath = defaultDir;
      }
    }
  }

  function handleCommitPatterns() {
    if (!patternDraft.trim()) {
      return;
    }
    scanConfig.addIgnorePatterns(patternDraft);
    patternDraft = "";
  }

  function handlePatternKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      handleCommitPatterns();
    }
  }

  function handlePatternPaste(event: ClipboardEvent) {
    const pasted = event.clipboardData?.getData("text");
    if (pasted && /[\r\n,]/.test(pasted)) {
      event.preventDefault();
      scanConfig.addIgnorePatterns(pasted);
    }
  }

  async function handleBrowseOutputFolder() {
    if (pickingOutput || controlsDisabled) {
      return;
    }
    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("scanner.toast.previewTitle"),
        message: i18n.t("scanner.toast.previewMessage"),
      });
      return;
    }

    pickingOutput = true;
    try {
      const defaultDir =
        scanConfig.saveFolderPath.trim() ||
        settings.settings?.default_save_directory?.trim() ||
        undefined;
      const picked = await pickSnapshotOutputFolder(
        defaultDir,
        i18n.t("dialogs.pickSnapshotOutputFolder"),
      );
      if (picked) {
        scanConfig.saveFolderPath = picked;
        scanConfig.lastError = null;
      }
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("dropzone.browseErrorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      pickingOutput = false;
    }
  }

  async function handleBrowseOutputFile() {
    if (pickingOutput || controlsDisabled) {
      return;
    }
    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("scanner.toast.previewTitle"),
        message: i18n.t("scanner.toast.previewMessage"),
      });
      return;
    }

    pickingOutput = true;
    try {
      const suggestedBase = target ? getBaseName(target.path) : "snapshot";
      const sanitizedBase = suggestedBase.replace(/[<>:"/\\|?*]+/g, "_").trim() || "snapshot";
      const defaultDir =
        (scanConfig.saveFilePath.trim() ? getParentDir(scanConfig.saveFilePath) : "") ||
        scanConfig.saveFolderPath.trim() ||
        settings.settings?.default_save_directory?.trim() ||
        undefined;

      const result = await pickSaveSnapshotFile({
        title: i18n.t("scanner.config.output.fileLabel"),
        default_directory: defaultDir,
        default_file_name: `${sanitizedBase}.hashed`,
        can_create_directories: true,
      });

      if (!result.cancelled && result.path) {
        scanConfig.saveFilePath = result.path;
        scanConfig.lastError = null;
      }
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("dropzone.browseErrorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      pickingOutput = false;
    }
  }

  async function handleAddIgnoreFile() {
    if (pickingIgnore || controlsDisabled) {
      return;
    }
    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("scanner.toast.previewTitle"),
        message: i18n.t("scanner.toast.previewMessage"),
      });
      return;
    }

    pickingIgnore = true;
    try {
      const defaultDir =
        (target?.kind === "directory" ? target.path : target ? getParentDir(target.path) : "") ||
        settings.settings?.default_scan_directory?.trim() ||
        undefined;
      const picked = await pickIgnoreFile(defaultDir, i18n.t("dialogs.pickIgnoreFile"));
      if (picked) {
        scanConfig.addIgnoreFile(picked);
      }
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("dropzone.browseErrorTitle"),
        message: formatDialogError(err),
      });
    } finally {
      pickingIgnore = false;
    }
  }
</script>

<div class="configurator">
  <!-- 1. Hash Algorithm -->
  <Card
    title={i18n.t("scanner.config.algorithm.title")}
    subtitle={i18n.t("scanner.config.algorithm.subtitle")}
  >
    <div class="algo-grid" role="radiogroup" aria-label={i18n.t("scanner.config.algorithm.title")}>
      {#each algorithms as algo (algo.id)}
        {@const selected = scanConfig.algorithm === algo.id}
        {@const badge = algorithmBadge(algo)}
        <button
          type="button"
          role="radio"
          aria-checked={selected}
          class="algo-option"
          class:is-selected={selected}
          disabled={controlsDisabled}
          onclick={() => {
            scanConfig.algorithm = algo.id;
            scanConfig.lastError = null;
          }}
        >
          <div class="algo-top">
            <span class="algo-name">{algo.name}</span>
            <span class="algo-bits mono">
              {i18n.t("scanner.config.algorithm.bits", {
                bits: i18n.formatNumber(algo.digest_bytes * 8),
              })}
            </span>
          </div>
          <div class="algo-bottom">
            <Badge tone={selected ? "info" : badge.tone}>{badge.label}</Badge>
          </div>
        </button>
      {/each}
    </div>

    <p class="algo-description">{i18n.t(selectedAlgorithmDescKey)}</p>
  </Card>

  {#if isSingleFileMode}
    <!-- Single-file mode: Optional expected hash verification -->
    <Card
      title={i18n.t("scanner.config.singleFile.title")}
      subtitle={i18n.t("scanner.config.singleFile.subtitle")}
    >
      <div class="field-group">
        <label class="field-label" for="scanner-expected-hash">
          {i18n.t("scanner.config.singleFile.expectedHashLabel")}
        </label>
        <div class="input-row">
          <input
            id="scanner-expected-hash"
            type="text"
            class="text-input mono"
            autocomplete="off"
            spellcheck="false"
            disabled={controlsDisabled}
            placeholder={i18n.t("scanner.config.singleFile.expectedHashPlaceholder")}
            bind:value={scanConfig.expectedHash}
          />
          {#if scanConfig.expectedHash.length > 0}
            <Button
              variant="ghost"
              size="sm"
              disabled={controlsDisabled}
              onclick={() => {
                scanConfig.expectedHash = "";
              }}
            >
              {i18n.t("scanner.config.output.clearPath")}
            </Button>
          {/if}
        </div>
        <p class="field-hint">{i18n.t("scanner.config.singleFile.expectedHashHint")}</p>
      </div>
    </Card>
  {:else}
    <div class="config-grid">
      <div class="config-col">
        <!-- 2. Snapshot Output, Compression & Encryption -->
        <Card
          title={i18n.t("scanner.config.output.title")}
          subtitle={i18n.t("scanner.config.output.subtitle")}
        >
      <div class="section-stack">
        <div
          class="mode-grid"
          role="radiogroup"
          aria-label={i18n.t("scanner.config.output.modeLabel")}
        >
          <button
            type="button"
            role="radio"
            aria-checked={scanConfig.saveMode === "session_only"}
            class="mode-card"
            class:is-selected={scanConfig.saveMode === "session_only"}
            disabled={controlsDisabled}
            onclick={() => selectSaveMode("session_only")}
          >
            <span class="mode-title">{i18n.t("scanner.config.output.modeSession")}</span>
            <span class="mode-hint">{i18n.t("scanner.config.output.modeSessionHint")}</span>
          </button>

          <button
            type="button"
            role="radio"
            aria-checked={scanConfig.saveMode === "folder"}
            class="mode-card"
            class:is-selected={scanConfig.saveMode === "folder"}
            disabled={controlsDisabled}
            onclick={() => selectSaveMode("folder")}
          >
            <span class="mode-title">{i18n.t("scanner.config.output.modeFolder")}</span>
            <span class="mode-hint">{i18n.t("scanner.config.output.modeFolderHint")}</span>
          </button>

          <button
            type="button"
            role="radio"
            aria-checked={scanConfig.saveMode === "exact_file"}
            class="mode-card"
            class:is-selected={scanConfig.saveMode === "exact_file"}
            disabled={controlsDisabled}
            onclick={() => selectSaveMode("exact_file")}
          >
            <span class="mode-title">{i18n.t("scanner.config.output.modeFile")}</span>
            <span class="mode-hint">{i18n.t("scanner.config.output.modeFileHint")}</span>
          </button>
        </div>

        {#if scanConfig.saveMode === "folder"}
          <div class="field-group">
            <label class="field-label" for="scanner-save-folder">
              {i18n.t("scanner.config.output.folderLabel")}
            </label>
            <div class="input-row">
              <input
                id="scanner-save-folder"
                type="text"
                class="text-input mono"
                disabled={controlsDisabled}
                placeholder={i18n.t("scanner.config.output.folderPlaceholder")}
                bind:value={scanConfig.saveFolderPath}
              />
              <Button
                variant="secondary"
                size="sm"
                loading={pickingOutput}
                disabled={controlsDisabled || pickingOutput}
                onclick={() => void handleBrowseOutputFolder()}
              >
                {i18n.t("scanner.config.output.browseAction")}
              </Button>
            </div>
          </div>
        {:else if scanConfig.saveMode === "exact_file"}
          <div class="field-group">
            <label class="field-label" for="scanner-save-file">
              {i18n.t("scanner.config.output.fileLabel")}
            </label>
            <div class="input-row">
              <input
                id="scanner-save-file"
                type="text"
                class="text-input mono"
                disabled={controlsDisabled}
                placeholder={i18n.t("scanner.config.output.filePlaceholder")}
                bind:value={scanConfig.saveFilePath}
              />
              <Button
                variant="secondary"
                size="sm"
                loading={pickingOutput}
                disabled={controlsDisabled || pickingOutput}
                onclick={() => void handleBrowseOutputFile()}
              >
                {i18n.t("scanner.config.output.browseAction")}
              </Button>
            </div>
          </div>
        {/if}

        {#if scanConfig.savesToDisk}
          <div class="divider"></div>

          <!-- Compression -->
          <div class="field-group">
            <div class="field-header">
              <span class="field-label">{i18n.t("scanner.config.output.compressionLabel")}</span>
              <Badge tone="neutral">
                {i18n.t("scanner.config.output.compressionLevelBadge", {
                  level: scanConfig.compressionLevel,
                })}
              </Badge>
            </div>

            <div class="compression-row">
              <div class="segmented" role="group" aria-label={i18n.t("scanner.config.output.compressionLabel")}>
                {#each compressionPresets as preset (preset.preset)}
                  {@const active = scanConfig.compressionLevel === preset.level}
                  <button
                    type="button"
                    class="segment-btn"
                    class:is-active={active}
                    disabled={controlsDisabled}
                    onclick={() => {
                      scanConfig.compressionLevel = preset.level;
                    }}
                  >
                    <span>{compressionPresetLabel(preset.preset)}</span>
                    <span class="segment-meta mono">{preset.level}</span>
                  </button>
                {/each}
              </div>

              <div class="slider-inline">
                <input
                  type="range"
                  class="range-input"
                  min="0"
                  max="9"
                  step="1"
                  aria-label={i18n.t("scanner.config.output.compressionSliderLabel")}
                  disabled={controlsDisabled}
                  value={scanConfig.compressionLevel}
                  oninput={(event) => {
                    scanConfig.compressionLevel = clampCompressionLevel(
                      Number((event.currentTarget as HTMLInputElement).value),
                    );
                  }}
                />
                <span class="range-readout mono">{scanConfig.compressionLevel}/9</span>
              </div>
            </div>
          </div>

          <div class="divider"></div>

          <!-- Encryption toggle & fields -->
          <div class="toggle-row">
            <div class="toggle-copy">
              <span class="toggle-label">{i18n.t("scanner.config.output.encryptLabel")}</span>
              <p class="toggle-hint">{i18n.t("scanner.config.output.encryptHint")}</p>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={scanConfig.encryptSnapshot}
              aria-label={i18n.t("scanner.config.output.encryptLabel")}
              class="switch"
              class:is-on={scanConfig.encryptSnapshot}
              disabled={controlsDisabled}
              onclick={() => {
                scanConfig.encryptSnapshot = !scanConfig.encryptSnapshot;
                if (!scanConfig.encryptSnapshot) {
                  scanConfig.clearPasswords();
                }
              }}
            >
              <span class="switch-thumb"></span>
            </button>
          </div>

          {#if scanConfig.encryptSnapshot}
            <div class="subpanel">
              <div class="password-grid">
                <div class="field-group">
                  <label class="field-label" for="scanner-enc-password">
                    {i18n.t("scanner.config.output.passwordLabel")}
                  </label>
                  <div class="password-wrapper">
                    <input
                      id="scanner-enc-password"
                      type={showPassword ? "text" : "password"}
                      class="text-input has-trailing"
                      autocomplete="new-password"
                      disabled={controlsDisabled}
                      placeholder={i18n.t("scanner.config.output.passwordPlaceholder")}
                      bind:value={scanConfig.encryptionPassword}
                    />
                    <button
                      type="button"
                      class="visibility-btn"
                      aria-label={showPassword
                        ? i18n.t("snapshotOpen.hidePassword")
                        : i18n.t("snapshotOpen.showPassword")}
                      disabled={controlsDisabled}
                      onclick={() => {
                        showPassword = !showPassword;
                      }}
                    >
                      {#if showPassword}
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
                </div>

                <div class="field-group">
                  <label class="field-label" for="scanner-enc-password-confirm">
                    {i18n.t("scanner.config.output.passwordConfirmLabel")}
                  </label>
                  <input
                    id="scanner-enc-password-confirm"
                    type={showPassword ? "text" : "password"}
                    class="text-input"
                    autocomplete="new-password"
                    disabled={controlsDisabled}
                    placeholder={i18n.t("scanner.config.output.passwordConfirmPlaceholder")}
                    bind:value={scanConfig.encryptionPasswordConfirm}
                  />
                </div>
              </div>

              <div class="field-group">
                <span class="field-label">{i18n.t("scanner.config.output.kdfLabel")}</span>
                <div class="kdf-grid" role="radiogroup" aria-label={i18n.t("scanner.config.output.kdfLabel")}>
                  {#each kdfOptions as opt (opt.id)}
                    {@const selected = scanConfig.kdfPreset === opt.id}
                    <button
                      type="button"
                      role="radio"
                      aria-checked={selected}
                      class="kdf-card"
                      class:is-selected={selected}
                      disabled={controlsDisabled}
                      onclick={() => {
                        scanConfig.kdfPreset = opt.id;
                      }}
                    >
                      <span class="kdf-title">{i18n.t(opt.labelKey)}</span>
                      <span class="kdf-hint">{i18n.t(opt.hintKey)}</span>
                    </button>
                  {/each}
                </div>
              </div>
            </div>
          {/if}

          <div class="divider"></div>

          <!-- Keep in session toggle -->
          <div class="toggle-row">
            <div class="toggle-copy">
              <span class="toggle-label">{i18n.t("scanner.config.output.keepInSessionLabel")}</span>
              <p class="toggle-hint">{i18n.t("scanner.config.output.keepInSessionHint")}</p>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={scanConfig.storeInSession}
              aria-label={i18n.t("scanner.config.output.keepInSessionLabel")}
              class="switch"
              class:is-on={scanConfig.storeInSession}
              disabled={controlsDisabled}
              onclick={() => {
                scanConfig.storeInSession = !scanConfig.storeInSession;
              }}
            >
              <span class="switch-thumb"></span>
            </button>
          </div>
        {/if}
      </div>
    </Card>

        <!-- 4. Performance & Concurrency -->
        <Card
          title={i18n.t("scanner.config.performance.title")}
          subtitle={i18n.t("scanner.config.performance.subtitle")}
        >
          <div class="section-stack">
            <div class="threads-control-row">
              <div class="segmented" role="radiogroup" aria-label={i18n.t("scanner.config.performance.threadsLabel")}>
                <button
                  type="button"
                  role="radio"
                  aria-checked={scanConfig.threadMode === "auto"}
                  class="segment-btn"
                  class:is-active={scanConfig.threadMode === "auto"}
                  disabled={controlsDisabled}
                  onclick={() => {
                    scanConfig.threadMode = "auto";
                  }}
                >
                  {i18n.t("scanner.config.performance.threadsAuto", {
                    count: i18n.formatNumber(defaultRayonThreads),
                  })}
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={scanConfig.threadMode === "custom"}
                  class="segment-btn"
                  class:is-active={scanConfig.threadMode === "custom"}
                  disabled={controlsDisabled}
                  onclick={() => {
                    scanConfig.threadMode = "custom";
                    if (scanConfig.customThreadCount < 1) {
                      scanConfig.customThreadCount = defaultRayonThreads;
                    }
                  }}
                >
                  {i18n.t("scanner.config.performance.threadsCustom")}
                </button>
              </div>

              {#if scanConfig.threadMode === "custom"}
                <div class="slider-inline">
                  <input
                    type="range"
                    class="range-input"
                    min="1"
                    max={maxThreads}
                    step="1"
                    aria-label={i18n.t("scanner.config.performance.threadsSliderLabel")}
                    disabled={controlsDisabled}
                    value={Math.min(maxThreads, Math.max(1, scanConfig.customThreadCount))}
                    oninput={(event) => {
                      scanConfig.customThreadCount = Math.max(
                        1,
                        Number((event.currentTarget as HTMLInputElement).value),
                      );
                    }}
                  />
                  <span class="range-readout mono">
                    {i18n.formatNumber(scanConfig.customThreadCount)} / {i18n.formatNumber(maxThreads)}
                  </span>
                </div>
              {:else}
                <p class="field-hint">
                  {i18n.t("scanner.config.performance.threadsAutoHint", {
                    count: i18n.formatNumber(defaultRayonThreads),
                  })}
                </p>
              {/if}
            </div>

            {#if app.info?.platform.elevated_scan_supported}
              <div class="divider"></div>

              <div class="toggle-row compact">
                <div class="toggle-copy">
                  <span class="toggle-label">{i18n.t("scanner.config.performance.elevatedLabel")}</span>
                  <p class="toggle-hint">{i18n.t("scanner.config.performance.elevatedHint")}</p>
                </div>
                <button
                  type="button"
                  role="switch"
                  aria-checked={scanConfig.elevatedScan}
                  aria-label={i18n.t("scanner.config.performance.elevatedLabel")}
                  class="switch"
                  class:is-on={scanConfig.elevatedScan}
                  disabled={controlsDisabled}
                  onclick={() => {
                    scanConfig.elevatedScan = !scanConfig.elevatedScan;
                  }}
                >
                  <span class="switch-thumb"></span>
                </button>
              </div>
            {/if}

            <p class="info-note">
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <circle cx="12" cy="12" r="9" />
                <path d="M12 16v-4" />
                <path d="M12 8h.01" />
              </svg>
              <span>{i18n.t("scanner.config.performance.symlinksNote")}</span>
            </p>
          </div>
        </Card>
      </div>

      <div class="config-col">
        <!-- 3. Filters & Ignore Rules -->
        <Card
          title={i18n.t("scanner.config.filters.title")}
          subtitle={i18n.t("scanner.config.filters.subtitle")}
        >
      <div class="section-stack">
        <!-- Hidden & System files -->
        <div class="subsection">
          <div class="field-header">
            <span class="subsection-title">{i18n.t("scanner.config.filters.hiddenHeading")}</span>
            <div class="preset-pills">
              <button
                type="button"
                class="pill-btn"
                class:is-active={activeHiddenPreset === "include_all"}
                disabled={controlsDisabled}
                onclick={() => scanConfig.applyHiddenPreset("include_all")}
              >
                {i18n.t("scanner.config.filters.presetIncludeAll")}
              </button>
              <button
                type="button"
                class="pill-btn"
                class:is-active={activeHiddenPreset === "exclude_hidden"}
                disabled={controlsDisabled}
                onclick={() => scanConfig.applyHiddenPreset("exclude_hidden")}
              >
                {i18n.t("scanner.config.filters.presetExcludeHidden")}
              </button>
              <button
                type="button"
                class="pill-btn"
                class:is-active={activeHiddenPreset === "exclude_all"}
                disabled={controlsDisabled}
                onclick={() => scanConfig.applyHiddenPreset("exclude_all")}
              >
                {i18n.t("scanner.config.filters.presetExcludeAll")}
              </button>
            </div>
          </div>

          <div class="toggle-list">
            <div class="toggle-row compact">
              <div class="toggle-copy">
                <span class="toggle-label">{i18n.t("scanner.config.filters.excludeDotfilesLabel")}</span>
                <p class="toggle-hint">{i18n.t("scanner.config.filters.excludeDotfilesHint")}</p>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={scanConfig.excludeDotfiles}
                aria-label={i18n.t("scanner.config.filters.excludeDotfilesLabel")}
                class="switch"
                class:is-on={scanConfig.excludeDotfiles}
                disabled={controlsDisabled}
                onclick={() => {
                  scanConfig.excludeDotfiles = !scanConfig.excludeDotfiles;
                }}
              >
                <span class="switch-thumb"></span>
              </button>
            </div>

            <div class="toggle-row compact">
              <div class="toggle-copy">
                <span class="toggle-label">{i18n.t("scanner.config.filters.excludeOsHiddenLabel")}</span>
                <p class="toggle-hint">{i18n.t("scanner.config.filters.excludeOsHiddenHint")}</p>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={scanConfig.excludeOsHidden}
                aria-label={i18n.t("scanner.config.filters.excludeOsHiddenLabel")}
                class="switch"
                class:is-on={scanConfig.excludeOsHidden}
                disabled={controlsDisabled}
                onclick={() => {
                  scanConfig.excludeOsHidden = !scanConfig.excludeOsHidden;
                }}
              >
                <span class="switch-thumb"></span>
              </button>
            </div>

            <div class="toggle-row compact">
              <div class="toggle-copy">
                <span class="toggle-label">{i18n.t("scanner.config.filters.excludeSystemFilesLabel")}</span>
                <p class="toggle-hint">{i18n.t("scanner.config.filters.excludeSystemFilesHint")}</p>
              </div>
              <button
                type="button"
                role="switch"
                aria-checked={scanConfig.excludeSystemFiles}
                aria-label={i18n.t("scanner.config.filters.excludeSystemFilesLabel")}
                class="switch"
                class:is-on={scanConfig.excludeSystemFiles}
                disabled={controlsDisabled}
                onclick={() => {
                  scanConfig.excludeSystemFiles = !scanConfig.excludeSystemFiles;
                }}
              >
                <span class="switch-thumb"></span>
              </button>
            </div>
          </div>
        </div>

        <div class="divider"></div>

        <!-- Ignore patterns -->
        <div class="subsection">
          <div class="field-header">
            <span class="subsection-title">{i18n.t("scanner.config.filters.ignoreHeading")}</span>
            {#if scanConfig.ignorePatterns.length > 0}
              <Button
                variant="ghost"
                size="sm"
                disabled={controlsDisabled}
                onclick={() => scanConfig.clearIgnorePatterns()}
              >
                {i18n.t("scanner.config.filters.ignoreClearAction")}
              </Button>
            {/if}
          </div>

          <div class="input-row">
            <input
              type="text"
              class="text-input mono"
              disabled={controlsDisabled}
              placeholder={i18n.t("scanner.config.filters.ignoreInputPlaceholder")}
              bind:value={patternDraft}
              onkeydown={handlePatternKeydown}
              onpaste={handlePatternPaste}
            />
            <Button
              variant="secondary"
              size="sm"
              disabled={controlsDisabled || !patternDraft.trim()}
              onclick={handleCommitPatterns}
            >
              {i18n.t("scanner.config.filters.ignoreAddAction")}
            </Button>
          </div>

          {#if scanConfig.ignorePatterns.length > 0}
            <div class="chip-wrap">
              {#each scanConfig.ignorePatterns as pattern (pattern)}
                <span class="active-chip mono">
                  <span>{pattern}</span>
                  <button
                    type="button"
                    class="chip-remove"
                    aria-label={i18n.t("scanner.config.filters.removeItem", { item: pattern })}
                    disabled={controlsDisabled}
                    onclick={() => scanConfig.removeIgnorePattern(pattern)}
                  >
                    ×
                  </button>
                </span>
              {/each}
            </div>
          {:else}
            <p class="field-hint">{i18n.t("scanner.config.filters.ignoreEmptyHint")}</p>
          {/if}

          <div class="toggle-row compact">
            <div class="toggle-copy">
              <span class="toggle-label">{i18n.t("scanner.config.filters.ignoreCaseLabel")}</span>
            </div>
            <button
              type="button"
              role="switch"
              aria-checked={scanConfig.ignoreCaseInsensitive}
              aria-label={i18n.t("scanner.config.filters.ignoreCaseLabel")}
              class="switch"
              class:is-on={scanConfig.ignoreCaseInsensitive}
              disabled={controlsDisabled}
              onclick={() => {
                scanConfig.ignoreCaseInsensitive = !scanConfig.ignoreCaseInsensitive;
              }}
            >
              <span class="switch-thumb"></span>
            </button>
          </div>

          <!-- External ignore files -->
          <div class="field-group">
            <div class="field-header">
              <span class="field-label">{i18n.t("scanner.config.filters.ignoreFilesLabel")}</span>
              <Button
                variant="secondary"
                size="sm"
                loading={pickingIgnore}
                disabled={controlsDisabled || pickingIgnore}
                onclick={() => void handleAddIgnoreFile()}
              >
                {i18n.t("scanner.config.filters.ignoreAddFileAction")}
              </Button>
            </div>

            {#if scanConfig.ignoreFiles.length > 0}
              <ul class="file-chip-list">
                {#each scanConfig.ignoreFiles as filePath (filePath)}
                  <li class="file-chip-row">
                    <span class="file-chip-name">{getBaseName(filePath)}</span>
                    <code class="file-chip-path" title={filePath}>{filePath}</code>
                    <button
                      type="button"
                      class="chip-remove"
                      aria-label={i18n.t("scanner.config.filters.removeItem", { item: filePath })}
                      disabled={controlsDisabled}
                      onclick={() => scanConfig.removeIgnoreFile(filePath)}
                    >
                      ×
                    </button>
                  </li>
                {/each}
              </ul>
            {:else}
              <p class="field-hint">{i18n.t("scanner.config.filters.ignoreFileEmpty")}</p>
            {/if}
          </div>
        </div>
      </div>
    </Card>
      </div>
    </div>
  {/if}
</div>

<style>
  .configurator {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .config-grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-4);
    align-items: start;
  }

  .config-col {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
    min-width: 0;
  }

  @media (min-width: 1200px) {
    .config-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  .section-stack {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .subsection {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .subsection-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .divider {
    height: 1px;
    background-color: var(--border-subtle);
  }

  /* Algorithm Grid */
  .algo-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(136px, 1fr));
    gap: var(--space-2);
  }

  .algo-option {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    text-align: left;
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .algo-option:hover:not(:disabled) {
    border-color: var(--border-strong);
    background-color: var(--bg-hover);
  }

  .algo-option.is-selected {
    border-color: var(--accent);
    background-color: var(--accent-soft);
    box-shadow: 0 0 0 1px var(--accent-border);
  }

  .algo-option:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .algo-top {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .algo-name {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .algo-bits {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .algo-bottom {
    display: flex;
    align-items: center;
  }

  .algo-description {
    margin-top: var(--space-3);
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  /* Save Mode Cards */
  .mode-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2);
  }

  @media (max-width: 720px) {
    .mode-grid {
      grid-template-columns: 1fr;
    }
  }

  .mode-card {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    text-align: left;
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast);
  }

  .mode-card:hover:not(:disabled) {
    border-color: var(--border-strong);
    background-color: var(--bg-hover);
  }

  .mode-card.is-selected {
    border-color: var(--accent);
    background-color: var(--accent-soft);
  }

  .mode-card:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  .mode-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .mode-hint {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.35;
  }

  /* Form Fields */
  .field-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .field-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .field-label {
    font-size: var(--text-xs);
    font-weight: 500;
    color: var(--text-secondary);
  }

  .field-hint {
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.4;
  }

  .input-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .text-input {
    width: 100%;
    min-width: 0;
    height: 36px;
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-primary);
    font-size: var(--text-sm);
    transition: border-color var(--transition-fast);
  }

  .text-input.has-trailing {
    padding-right: 38px;
  }

  .text-input:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .text-input:disabled {
    opacity: 0.6;
  }

  .password-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
  }

  @media (max-width: 640px) {
    .password-grid {
      grid-template-columns: 1fr;
    }
  }

  .password-wrapper {
    position: relative;
    display: flex;
    align-items: center;
  }

  .visibility-btn {
    position: absolute;
    right: 5px;
    width: 26px;
    height: 26px;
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
    width: 15px;
    height: 15px;
  }

  .subpanel {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-4);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
  }

  .kdf-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2);
  }

  @media (max-width: 640px) {
    .kdf-grid {
      grid-template-columns: 1fr;
    }
  }

  .kdf-card {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    text-align: left;
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast);
  }

  .kdf-card:hover:not(:disabled) {
    border-color: var(--border-strong);
  }

  .kdf-card.is-selected {
    border-color: var(--accent);
    background-color: var(--accent-soft);
  }

  .kdf-title {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-primary);
  }

  .kdf-hint {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  /* Segmented Control & Sliders */
  .compression-row,
  .threads-control-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-3);
  }

  .segmented {
    display: inline-flex;
    align-items: center;
    padding: 3px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    gap: 2px;
  }

  .segment-btn {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    height: 28px;
    padding: 0 var(--space-3);
    border: none;
    border-radius: calc(var(--radius-md) - 2px);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .segment-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }

  .segment-btn.is-active {
    background-color: var(--bg-surface);
    color: var(--text-primary);
    box-shadow: var(--shadow-xs);
  }

  .segment-meta {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .slider-inline {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    flex: 1 1 180px;
    min-width: 160px;
  }

  .range-input {
    flex: 1 1 auto;
    accent-color: var(--accent);
    cursor: pointer;
  }

  .range-readout {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
    min-width: 3.5ch;
    text-align: right;
  }

  /* Toggle Switch */
  .toggle-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .toggle-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-4);
  }

  .toggle-row.compact {
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
  }

  .toggle-copy {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .toggle-label {
    font-size: var(--text-sm);
    font-weight: 500;
    color: var(--text-primary);
  }

  .toggle-hint {
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.35;
  }

  .switch {
    position: relative;
    width: 38px;
    height: 22px;
    padding: 2px;
    border: 1px solid var(--border-default);
    border-radius: var(--radius-full);
    background-color: var(--bg-active);
    flex-shrink: 0;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast);
  }

  .switch.is-on {
    background-color: var(--accent);
    border-color: var(--accent);
  }

  .switch:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .switch-thumb {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: var(--radius-full);
    background-color: #ffffff;
    box-shadow: var(--shadow-xs);
    transform: translateX(0);
    transition: transform var(--transition-fast);
  }

  .switch.is-on .switch-thumb {
    transform: translateX(16px);
  }

  /* Presets & Chips */
  .preset-pills {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .pill-btn {
    height: 24px;
    padding: 0 var(--space-2);
    border-radius: var(--radius-full);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 0.6875rem;
    font-weight: 500;
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .pill-btn:hover:not(:disabled) {
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .pill-btn.is-active {
    border-color: var(--accent-border);
    background-color: var(--accent-soft);
    color: var(--accent-text);
  }

  .chip-wrap {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1);
  }

  .active-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 6px 0 var(--space-2);
    border-radius: var(--radius-sm);
    border: 1px solid var(--accent-border);
    background-color: var(--accent-soft);
    color: var(--accent-text);
    font-size: var(--text-xs);
  }

  .chip-remove {
    width: 18px;
    height: 18px;
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: inherit;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 0.9rem;
    line-height: 1;
    opacity: 0.75;
  }

  .chip-remove:hover:not(:disabled) {
    opacity: 1;
    background-color: var(--bg-hover);
  }

  .file-chip-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .file-chip-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    font-size: var(--text-xs);
  }

  .file-chip-name {
    font-weight: 600;
    color: var(--text-primary);
    flex-shrink: 0;
  }

  .file-chip-path {
    min-width: 0;
    flex: 1 1 auto;
    color: var(--text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* Info Note */
  .info-note {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.4;
  }

  .info-note svg {
    width: 15px;
    height: 15px;
    flex-shrink: 0;
    margin-top: 1px;
    color: var(--text-muted);
  }
</style>
