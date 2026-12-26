<script lang="ts">
  import { onMount } from "svelte";
  import {
    formatNotificationError,
    pickFolder,
    sendTestNotification,
    type DiffViewMode,
    type HashAlgorithm,
    type UpdateNotificationSettingsRequest,
    type UpdateSettingsRequest,
  } from "../../api";
  import { getAppStores } from "../../stores";
  import {
    Badge,
    Button,
    Card,
    FontSelector,
    LanguageSwitcher,
    RevealInExplorerButton,
    SectionHeader,
    ThemeSelector,
    ThemeSwitcher,
  } from "../ui";

  const { app, i18n, scanConfig, settings, workspace } = getAppStores();

  const FALLBACK_ALGORITHMS: ReadonlyArray<{ id: HashAlgorithm; name: string }> = [
    { id: "Blake3", name: "BLAKE3" },
    { id: "Sha256", name: "SHA-256" },
    { id: "Sha512", name: "SHA-512" },
    { id: "Md5", name: "MD5" },
    { id: "XxHash64", name: "XXH64" },
    { id: "XxHash3", name: "XXH3-64" },
    { id: "XxHash128", name: "XXH3-128" },
  ];

  const DURATION_PRESETS_SEC = [0, 5, 15, 30] as const;

  const SETTINGS_CATEGORIES = [
    "appearance",
    "scanner",
    "filters",
    "diff",
    "notifications",
  ] as const;

  type SettingsCategory = (typeof SETTINGS_CATEGORIES)[number];

  let activeCategory = $state<SettingsCategory>("appearance");
  let isScrolled = $state(false);
  let stickyHeaderEl = $state<HTMLDivElement | null>(null);
  let sectionEls: Partial<Record<SettingsCategory, HTMLElement>> = {};
  let scrollLockTimer: ReturnType<typeof setTimeout> | null = null;

  let ignoreInput = $state("");
  let sendingTestNotification = $state(false);
  let pickingDir = $state<"scan" | "save" | null>(null);
  let resetting = $state(false);

  // Live slider draft values for instant readout while dragging; persisted once on release.
  let draftCompression = $state<number | null>(null);
  let draftThreads = $state<number | null>(null);
  let draftMaxRecent = $state<number | null>(null);
  let draftMinDurationSec = $state<number | null>(null);

  function findScrollContainer(node: HTMLElement | null): HTMLElement | null {
    let current = node?.parentElement ?? null;
    while (current) {
      const style = getComputedStyle(current);
      if (
        style.overflowY === "auto" ||
        style.overflowY === "scroll" ||
        style.overflowY === "overlay"
      ) {
        return current;
      }
      current = current.parentElement;
    }
    return null;
  }

  function scrollToCategory(category: SettingsCategory) {
    activeCategory = category;

    const container = findScrollContainer(stickyHeaderEl);
    const target = sectionEls[category];
    if (!container || !target) {
      target?.scrollIntoView({ behavior: "smooth", block: "start" });
      return;
    }

    if (scrollLockTimer !== null) {
      clearTimeout(scrollLockTimer);
    }
    scrollLockTimer = setTimeout(() => {
      scrollLockTimer = null;
    }, 550);

    if (category === SETTINGS_CATEGORIES[0]) {
      container.scrollTo({ top: 0, behavior: "smooth" });
      return;
    }

    const headerHeight = stickyHeaderEl?.getBoundingClientRect().height ?? 0;
    const containerRect = container.getBoundingClientRect();
    const targetRect = target.getBoundingClientRect();
    const top = Math.max(
      0,
      targetRect.top - containerRect.top + container.scrollTop - headerHeight - 16,
    );
    container.scrollTo({ top, behavior: "smooth" });
  }

  onMount(() => {
    const container = findScrollContainer(stickyHeaderEl);
    if (!container) {
      return;
    }

    const updateScrollState = () => {
      isScrolled = container.scrollTop > 4;

      if (scrollLockTimer !== null) {
        return;
      }

      const nearBottom =
        container.scrollTop + container.clientHeight >= container.scrollHeight - 8;
      if (nearBottom) {
        activeCategory = SETTINGS_CATEGORIES[SETTINGS_CATEGORIES.length - 1];
        return;
      }

      const headerHeight = stickyHeaderEl?.getBoundingClientRect().height ?? 0;
      const containerTop = container.getBoundingClientRect().top;
      const threshold = containerTop + headerHeight + 36;

      let current: SettingsCategory = SETTINGS_CATEGORIES[0];
      for (const cat of SETTINGS_CATEGORIES) {
        const el = sectionEls[cat];
        if (!el) {
          continue;
        }
        if (el.getBoundingClientRect().top <= threshold) {
          current = cat;
        } else {
          break;
        }
      }
      activeCategory = current;
    };

    updateScrollState();
    container.addEventListener("scroll", updateScrollState, { passive: true });
    return () => {
      container.removeEventListener("scroll", updateScrollState);
      if (scrollLockTimer !== null) {
        clearTimeout(scrollLockTimer);
        scrollLockTimer = null;
      }
    };
  });

  const algorithms = $derived(
    app.info?.capabilities.supported_algorithms.length
      ? app.info.capabilities.supported_algorithms
      : FALLBACK_ALGORITHMS,
  );

  const customTitlebarSupported = $derived(
    Boolean(app.info?.platform.custom_titlebar_supported),
  );
  const customTitlebarActive = $derived(Boolean(app.info?.custom_titlebar_active));
  const customTitlebarEnabled = $derived(settings.settings?.custom_titlebar_enabled ?? true);
  const customTitlebarRestartRequired = $derived(
    customTitlebarSupported &&
      settings.settings !== null &&
      customTitlebarEnabled !== customTitlebarActive,
  );

  const defaultAlgorithm = $derived<HashAlgorithm>(
    settings.settings?.default_algorithm ??
      app.info?.capabilities.default_algorithm ??
      "Blake3",
  );
  const defaultCompression = $derived(
    settings.settings?.default_compression_level ??
      app.info?.capabilities.default_compression_level ??
      6,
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
  const configuredThreadCount = $derived(settings.settings?.default_thread_count ?? null);
  const threadMode = $derived<"auto" | "custom">(
    configuredThreadCount !== null && configuredThreadCount > 0 ? "custom" : "auto",
  );
  const effectiveCustomThreads = $derived(
    configuredThreadCount !== null && configuredThreadCount > 0
      ? Math.min(maxThreads, configuredThreadCount)
      : defaultRayonThreads,
  );

  const defaultScanDir = $derived(settings.settings?.default_scan_directory?.trim() || null);
  const defaultSaveDir = $derived(settings.settings?.default_save_directory?.trim() || null);

  const hiddenFilter = $derived(
    settings.settings?.default_hidden_filter ?? {
      exclude_dotfiles: false,
      exclude_os_hidden: false,
      exclude_system_files: false,
    },
  );
  const defaultIgnorePatterns = $derived(settings.settings?.default_ignore_patterns ?? []);
  const defaultIgnoreCaseInsensitive = $derived(
    settings.settings?.default_ignore_case_insensitive ?? false,
  );

  const diffViewMode = $derived<DiffViewMode>(settings.settings?.diff_view_mode ?? "unified");
  const diffHideUnchanged = $derived(settings.settings?.diff_hide_unchanged ?? false);
  const maxRecentFiles = $derived(settings.settings?.max_recent_files ?? 15);

  const notif = $derived(
    settings.notifications ?? {
      enabled: true,
      only_when_unfocused: true,
      min_duration_ms: 5000,
      notify_on_error: true,
      locale: i18n.locale,
      sound: null,
    },
  );
  const minDurationSeconds = $derived(Math.round(notif.min_duration_ms / 1000));
  const notifPermission = $derived(settings.notificationPermission);

  const displayCompression = $derived(draftCompression ?? defaultCompression);
  const displayCustomThreads = $derived(draftThreads ?? effectiveCustomThreads);
  const displayMaxRecent = $derived(draftMaxRecent ?? maxRecentFiles);
  const displayMinDurationSec = $derived(draftMinDurationSec ?? minDurationSeconds);

  async function savePatch(
    changes: UpdateSettingsRequest,
    errorTitle = i18n.t("settings.saveErrorTitle"),
  ): Promise<void> {
    const previous = settings.settings;
    const shouldSyncScanner = !scanConfig.differsFromSettings(previous);
    const updated = await settings.patch(changes);
    if (!updated && settings.error) {
      workspace.notify({
        tone: "danger",
        title: errorTitle,
        message: settings.error,
      });
      return;
    }
    if (updated && shouldSyncScanner) {
      scanConfig.applyDefaults(updated, defaultRayonThreads);
    }
  }

  async function saveNotifPatch(changes: UpdateNotificationSettingsRequest): Promise<void> {
    const updated = await settings.patchNotifications(changes);
    if (!updated && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("settings.saveErrorTitle"),
        message: settings.error,
      });
    }
  }

  async function toggleCustomTitlebar() {
    await savePatch(
      { custom_titlebar_enabled: !customTitlebarEnabled },
      i18n.t("settings.appearanceCard.customTitlebarSaveErrorTitle"),
    );
  }

  async function handlePickDefaultDirectory(kind: "scan" | "save") {
    pickingDir = kind;
    try {
      const current = kind === "scan" ? defaultScanDir : defaultSaveDir;
      const picked = await pickFolder({
        title:
          kind === "scan"
            ? i18n.t("dialogs.pickScanFolder")
            : i18n.t("dialogs.pickSnapshotOutputFolder"),
        default_directory: current ?? undefined,
        can_create_directories: kind === "save",
      });
      if (!picked) {
        return;
      }
      if (kind === "scan") {
        await savePatch({ default_scan_directory: picked });
      } else {
        await savePatch({ default_save_directory: picked });
      }
    } finally {
      pickingDir = null;
    }
  }

  async function handleAddIgnorePatterns() {
    const raw = ignoreInput.trim();
    if (!raw) {
      return;
    }
    const entries = raw
      .split(/[\n,]+/)
      .map((item) => item.trim())
      .filter((item) => item.length > 0);
    if (entries.length === 0) {
      ignoreInput = "";
      return;
    }
    const merged = [...defaultIgnorePatterns];
    for (const entry of entries) {
      if (!merged.includes(entry)) {
        merged.push(entry);
      }
    }
    ignoreInput = "";
    await savePatch({ default_ignore_patterns: merged });
  }

  function handleIgnoreKeydown(event: KeyboardEvent) {
    if (event.key === "Enter") {
      event.preventDefault();
      void handleAddIgnorePatterns();
    }
  }

  async function handleRemoveIgnorePattern(pattern: string) {
    const next = defaultIgnorePatterns.filter((item) => item !== pattern);
    await savePatch({ default_ignore_patterns: next });
  }

  async function handleSendTestNotification() {
    sendingTestNotification = true;
    try {
      const res = await sendTestNotification({ locale: i18n.locale });
      if (res.delivered) {
        workspace.notify({
          tone: "success",
          title: i18n.t("settings.notificationsCard.testSentTitle"),
          message: i18n.t("settings.notificationsCard.testSentMessage"),
        });
      } else {
        workspace.notify({
          tone: "warning",
          title: i18n.t("settings.notificationsCard.testSuppressedTitle"),
          message: i18n.t("settings.notificationsCard.testSuppressedMessage", {
            outcome: res.outcome,
          }),
        });
      }
    } catch (err) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("settings.notificationsCard.testSuppressedTitle"),
        message: formatNotificationError(err),
      });
    } finally {
      sendingTestNotification = false;
    }
  }

  async function handleResetDefaults() {
    resetting = true;
    try {
      const updated = await settings.reset(true);
      if (updated) {
        scanConfig.applyDefaults(updated, defaultRayonThreads);
        workspace.notify({
          tone: "success",
          title: i18n.t("settings.resetSuccessTitle"),
          message: i18n.t("settings.resetSuccessMessage"),
        });
      } else if (settings.error) {
        workspace.notify({
          tone: "danger",
          title: i18n.t("settings.saveErrorTitle"),
          message: settings.error,
        });
      }
    } finally {
      resetting = false;
    }
  }
</script>

<div
  class={["settings-sticky-header", isScrolled && "is-scrolled"]}
  bind:this={stickyHeaderEl}
>
  <SectionHeader title={i18n.t("settings.title")} description={i18n.t("settings.description")}>
    {#snippet actions()}
      <Button
        variant="ghost"
        size="sm"
        loading={resetting}
        disabled={resetting}
        onclick={() => void handleResetDefaults()}
      >
        {i18n.t("settings.resetAction")}
      </Button>
    {/snippet}
  </SectionHeader>

  <nav
    class="category-bar"
    aria-label={i18n.t("settings.categories.ariaLabel")}
  >
    <button
      type="button"
      aria-current={activeCategory === "appearance" ? "location" : undefined}
      class={["category-tab", activeCategory === "appearance" && "is-active"]}
      onclick={() => scrollToCategory("appearance")}
    >
      {i18n.t("settings.categories.appearance")}
    </button>
    <button
      type="button"
      aria-current={activeCategory === "scanner" ? "location" : undefined}
      class={["category-tab", activeCategory === "scanner" && "is-active"]}
      onclick={() => scrollToCategory("scanner")}
    >
      {i18n.t("settings.categories.scanner")}
    </button>
    <button
      type="button"
      aria-current={activeCategory === "filters" ? "location" : undefined}
      class={["category-tab", activeCategory === "filters" && "is-active"]}
      onclick={() => scrollToCategory("filters")}
    >
      {i18n.t("settings.categories.filters")}
    </button>
    <button
      type="button"
      aria-current={activeCategory === "diff" ? "location" : undefined}
      class={["category-tab", activeCategory === "diff" && "is-active"]}
      onclick={() => scrollToCategory("diff")}
    >
      {i18n.t("settings.categories.diff")}
    </button>
    <button
      type="button"
      aria-current={activeCategory === "notifications" ? "location" : undefined}
      class={["category-tab", activeCategory === "notifications" && "is-active"]}
      onclick={() => scrollToCategory("notifications")}
    >
      {i18n.t("settings.categories.notifications")}
    </button>
  </nav>
</div>

<div class="settings-stack">
  <section
    id="settings-appearance"
    class="category-section"
    aria-label={i18n.t("settings.categories.appearance")}
    bind:this={sectionEls.appearance}
  >
      <div class="category-eyebrow">
        <span class="category-tag">{i18n.t("settings.categories.appearance")}</span>
      </div>
      <Card
        title={i18n.t("settings.appearanceCard.title")}
        subtitle={i18n.t("settings.appearanceCard.subtitle")}
      >
      <div class="setting-rows">
        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-label">{i18n.t("settings.appearanceCard.themeLabel")}</span>
            <p class="setting-hint">{i18n.t("settings.appearanceCard.themeHint")}</p>
          </div>
          <div class="setting-control">
            <ThemeSwitcher />
          </div>
        </div>

        <div class="setting-row is-stacked">
          <div class="setting-copy">
            <span class="setting-label">{i18n.t("settings.appearanceCard.themePresetsLabel")}</span>
            <p class="setting-hint">{i18n.t("settings.appearanceCard.themePresetsHint")}</p>
          </div>
          <ThemeSelector />
        </div>

        <div class="setting-row is-stacked">
          <div class="setting-copy">
            <span class="setting-label">{i18n.t("settings.appearanceCard.fontLabel")}</span>
            <p class="setting-hint">{i18n.t("settings.appearanceCard.fontHint")}</p>
          </div>
          <FontSelector />
        </div>

        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-label">{i18n.t("settings.appearanceCard.languageLabel")}</span>
            <p class="setting-hint">{i18n.t("settings.appearanceCard.languageHint")}</p>
          </div>
          <div class="setting-control">
            <LanguageSwitcher fullNames />
          </div>
        </div>

        {#if customTitlebarSupported}
          <div class="setting-row">
            <div class="setting-copy">
              <span class="setting-label-row">
                <span class="setting-label" id="custom-titlebar-label">
                  {i18n.t("settings.appearanceCard.customTitlebarLabel")}
                </span>
                {#if customTitlebarRestartRequired}
                  <Badge tone="warning">
                    {i18n.t("settings.appearanceCard.restartRequired")}
                  </Badge>
                {/if}
              </span>
              <p class="setting-hint">{i18n.t("settings.appearanceCard.customTitlebarHint")}</p>
            </div>
            <div class="setting-control">
              <button
                type="button"
                role="switch"
                aria-checked={customTitlebarEnabled}
                aria-labelledby="custom-titlebar-label"
                class="toggle-switch"
                class:is-on={customTitlebarEnabled}
                
                onclick={() => void toggleCustomTitlebar()}
              >
                <span class="toggle-thumb" aria-hidden="true"></span>
              </button>
            </div>
          </div>
        {/if}
      </div>
    </Card>
  </section>

  <section
    id="settings-scanner"
    class="category-section"
    aria-label={i18n.t("settings.categories.scanner")}
    bind:this={sectionEls.scanner}
  >
      <div class="category-eyebrow">
        <span class="category-tag">{i18n.t("settings.categories.scanner")}</span>
      </div>
      <Card
        title={i18n.t("settings.scannerCard.title")}
        subtitle={i18n.t("settings.scannerCard.subtitle")}
      >
        <div class="setting-rows">
          <div class="setting-row">
            <div class="setting-copy">
              <label class="setting-label" for="settings-default-algorithm">
                {i18n.t("settings.scannerCard.algorithmLabel")}
              </label>
              <p class="setting-hint">{i18n.t("settings.scannerCard.algorithmHint")}</p>
            </div>
            <div class="setting-control">
              <div class="select-wrap">
                <select
                  id="settings-default-algorithm"
                  class="select-input mono"
                  value={defaultAlgorithm}
                  onchange={(event) => {
                    const algo = (event.currentTarget as HTMLSelectElement).value as HashAlgorithm;
                    void savePatch({ default_algorithm: algo });
                  }}
                >
                  {#each algorithms as algo (algo.id)}
                    <option value={algo.id}>{algo.name}</option>
                  {/each}
                </select>
                <svg
                  class="select-chevron"
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                  aria-hidden="true"
                >
                  <path d="m6 9 6 6 6-6" />
                </svg>
              </div>
            </div>
          </div>

          <div class="setting-row is-stacked">
            <div class="setting-row-head">
              <div class="setting-copy">
                <span class="setting-label">{i18n.t("settings.scannerCard.compressionLabel")}</span>
                <p class="setting-hint">{i18n.t("settings.scannerCard.compressionHint")}</p>
              </div>
              <div class="preset-pills">
                <button
                  type="button"
                  class="pill-btn"
                  class:is-active={displayCompression === 0}
                  onclick={() => {
                    draftCompression = null;
                    void savePatch({ default_compression_level: 0 });
                  }}
                >
                  {i18n.t("settings.scannerCard.compressionOff")}
                </button>
                <button
                  type="button"
                  class="pill-btn"
                  class:is-active={displayCompression === 1}
                  onclick={() => {
                    draftCompression = null;
                    void savePatch({ default_compression_level: 1 });
                  }}
                >
                  {i18n.t("settings.scannerCard.compressionFast")}
                </button>
                <button
                  type="button"
                  class="pill-btn"
                  class:is-active={displayCompression === 6}
                  onclick={() => {
                    draftCompression = null;
                    void savePatch({ default_compression_level: 6 });
                  }}
                >
                  {i18n.t("settings.scannerCard.compressionBalanced")}
                </button>
                <button
                  type="button"
                  class="pill-btn"
                  class:is-active={displayCompression === 9}
                  onclick={() => {
                    draftCompression = null;
                    void savePatch({ default_compression_level: 9 });
                  }}
                >
                  {i18n.t("settings.scannerCard.compressionMax")}
                </button>
              </div>
            </div>
            <div class="slider-row">
              <input
                type="range"
                class="range-input"
                min="0"
                max="9"
                step="1"
                aria-label={i18n.t("settings.scannerCard.compressionLabel")}
                value={displayCompression}
                oninput={(event) => {
                  draftCompression = Math.max(
                    0,
                    Math.min(9, Number((event.currentTarget as HTMLInputElement).value)),
                  );
                }}
                onchange={(event) => {
                  const level = Math.max(
                    0,
                    Math.min(9, Number((event.currentTarget as HTMLInputElement).value)),
                  );
                  draftCompression = null;
                  void savePatch({ default_compression_level: level });
                }}
              />
              <span class="value-pill mono">{displayCompression} / 9</span>
            </div>
          </div>

          <div class="setting-row is-stacked">
            <div class="setting-row-head">
              <div class="setting-copy">
                <span class="setting-label">{i18n.t("settings.scannerCard.threadsLabel")}</span>
                <p class="setting-hint">{i18n.t("settings.scannerCard.threadsHint")}</p>
              </div>
              <div
                class="segmented"
                role="radiogroup"
                aria-label={i18n.t("settings.scannerCard.threadsLabel")}
              >
                <button
                  type="button"
                  role="radio"
                  aria-checked={threadMode === "auto"}
                  class="segment-btn"
                  class:is-active={threadMode === "auto"}
                  
                  onclick={() => void savePatch({ default_thread_count: null })}
                >
                  {i18n.t("settings.scannerCard.threadsAuto", {
                    count: i18n.formatNumber(defaultRayonThreads),
                  })}
                </button>
                <button
                  type="button"
                  role="radio"
                  aria-checked={threadMode === "custom"}
                  class="segment-btn"
                  class:is-active={threadMode === "custom"}
                  
                  onclick={() => void savePatch({ default_thread_count: effectiveCustomThreads })}
                >
                  {i18n.t("settings.scannerCard.threadsCustom")}
                </button>
              </div>
            </div>

            {#if threadMode === "custom"}
              <div class="slider-row">
                <input
                  type="range"
                  class="range-input"
                  min="1"
                  max={maxThreads}
                  step="1"
                  aria-label={i18n.t("settings.scannerCard.threadsLabel")}
                  value={displayCustomThreads}
                  oninput={(event) => {
                    draftThreads = Math.max(
                      1,
                      Math.min(maxThreads, Number((event.currentTarget as HTMLInputElement).value)),
                    );
                  }}
                  onchange={(event) => {
                    const count = Math.max(
                      1,
                      Math.min(maxThreads, Number((event.currentTarget as HTMLInputElement).value)),
                    );
                    draftThreads = null;
                    void savePatch({ default_thread_count: count });
                  }}
                />
                <span class="value-pill mono">
                  {i18n.formatNumber(displayCustomThreads)} / {i18n.formatNumber(maxThreads)}
                </span>
              </div>
            {/if}
          </div>

          <div class="setting-row is-stacked">
            <div class="setting-copy">
              <span class="setting-label">{i18n.t("settings.scannerCard.scanDirLabel")}</span>
              <p class="setting-hint">{i18n.t("settings.scannerCard.scanDirHint")}</p>
            </div>
            <div class="dir-row">
              <div class="dir-display">
                {#if defaultScanDir}
                  <code class="path-code" title={defaultScanDir}>{defaultScanDir}</code>
                {:else}
                  <span class="muted">{i18n.t("settings.scannerCard.dirNotSet")}</span>
                {/if}
              </div>
              <div class="dir-actions">
                {#if defaultScanDir}
                  <RevealInExplorerButton path={defaultScanDir} variant="icon" size="xs" />
                  <Button
                    variant="ghost"
                    size="sm"
                    
                    onclick={() => void savePatch({ default_scan_directory: null })}
                  >
                    {i18n.t("settings.scannerCard.clear")}
                  </Button>
                {/if}
                <Button
                  variant="secondary"
                  size="sm"
                  loading={pickingDir === "scan"}
                  disabled={pickingDir !== null}
                  onclick={() => void handlePickDefaultDirectory("scan")}
                >
                  {i18n.t("settings.scannerCard.browse")}
                </Button>
              </div>
            </div>
          </div>

          <div class="setting-row is-stacked">
            <div class="setting-copy">
              <span class="setting-label">{i18n.t("settings.scannerCard.saveDirLabel")}</span>
              <p class="setting-hint">{i18n.t("settings.scannerCard.saveDirHint")}</p>
            </div>
            <div class="dir-row">
              <div class="dir-display">
                {#if defaultSaveDir}
                  <code class="path-code" title={defaultSaveDir}>{defaultSaveDir}</code>
                {:else}
                  <span class="muted">{i18n.t("settings.scannerCard.dirNotSet")}</span>
                {/if}
              </div>
              <div class="dir-actions">
                {#if defaultSaveDir}
                  <RevealInExplorerButton path={defaultSaveDir} variant="icon" size="xs" />
                  <Button
                    variant="ghost"
                    size="sm"
                    
                    onclick={() => void savePatch({ default_save_directory: null })}
                  >
                    {i18n.t("settings.scannerCard.clear")}
                  </Button>
                {/if}
                <Button
                  variant="secondary"
                  size="sm"
                  loading={pickingDir === "save"}
                  disabled={pickingDir !== null}
                  onclick={() => void handlePickDefaultDirectory("save")}
                >
                  {i18n.t("settings.scannerCard.browse")}
                </Button>
              </div>
            </div>
          </div>
        </div>
      </Card>
  </section>

  <section
    id="settings-filters"
    class="category-section"
    aria-label={i18n.t("settings.categories.filters")}
    bind:this={sectionEls.filters}
  >
      <div class="category-eyebrow">
        <span class="category-tag">{i18n.t("settings.categories.filters")}</span>
      </div>
      <Card
        title={i18n.t("settings.filtersCard.title")}
        subtitle={i18n.t("settings.filtersCard.subtitle")}
      >
        <div class="setting-rows">
          <div class="setting-row">
            <div class="setting-copy">
              <span class="setting-label" id="filter-dotfiles-label">
                {i18n.t("settings.filtersCard.dotfilesLabel")}
              </span>
              <p class="setting-hint">{i18n.t("settings.filtersCard.dotfilesHint")}</p>
            </div>
            <div class="setting-control">
              <button
                type="button"
                role="switch"
                aria-checked={hiddenFilter.exclude_dotfiles}
                aria-labelledby="filter-dotfiles-label"
                class="toggle-switch"
                class:is-on={hiddenFilter.exclude_dotfiles}
                
                onclick={() =>
                  void savePatch({
                    default_hidden_filter: {
                      ...hiddenFilter,
                      exclude_dotfiles: !hiddenFilter.exclude_dotfiles,
                    },
                  })}
              >
                <span class="toggle-thumb" aria-hidden="true"></span>
              </button>
            </div>
          </div>

          <div class="setting-row">
            <div class="setting-copy">
              <span class="setting-label" id="filter-os-hidden-label">
                {i18n.t("settings.filtersCard.osHiddenLabel")}
              </span>
              <p class="setting-hint">{i18n.t("settings.filtersCard.osHiddenHint")}</p>
            </div>
            <div class="setting-control">
              <button
                type="button"
                role="switch"
                aria-checked={hiddenFilter.exclude_os_hidden}
                aria-labelledby="filter-os-hidden-label"
                class="toggle-switch"
                class:is-on={hiddenFilter.exclude_os_hidden}
                
                onclick={() =>
                  void savePatch({
                    default_hidden_filter: {
                      ...hiddenFilter,
                      exclude_os_hidden: !hiddenFilter.exclude_os_hidden,
                    },
                  })}
              >
                <span class="toggle-thumb" aria-hidden="true"></span>
              </button>
            </div>
          </div>

          <div class="setting-row">
            <div class="setting-copy">
              <span class="setting-label" id="filter-system-label">
                {i18n.t("settings.filtersCard.systemFilesLabel")}
              </span>
              <p class="setting-hint">{i18n.t("settings.filtersCard.systemFilesHint")}</p>
            </div>
            <div class="setting-control">
              <button
                type="button"
                role="switch"
                aria-checked={hiddenFilter.exclude_system_files}
                aria-labelledby="filter-system-label"
                class="toggle-switch"
                class:is-on={hiddenFilter.exclude_system_files}
                
                onclick={() =>
                  void savePatch({
                    default_hidden_filter: {
                      ...hiddenFilter,
                      exclude_system_files: !hiddenFilter.exclude_system_files,
                    },
                  })}
              >
                <span class="toggle-thumb" aria-hidden="true"></span>
              </button>
            </div>
          </div>

          <div class="setting-row is-stacked">
            <div class="setting-copy">
              <span class="setting-label">{i18n.t("settings.filtersCard.ignorePatternsLabel")}</span>
              <p class="setting-hint">{i18n.t("settings.filtersCard.ignorePatternsHint")}</p>
            </div>

            <div class="input-row">
              <input
                type="text"
                class="text-input mono"
                placeholder={i18n.t("settings.filtersCard.ignorePlaceholder")}
                
                bind:value={ignoreInput}
                onkeydown={handleIgnoreKeydown}
              />
              <Button
                variant="secondary"
                size="sm"
                disabled={ignoreInput.trim().length === 0}
                onclick={() => void handleAddIgnorePatterns()}
              >
                {i18n.t("settings.filtersCard.ignoreAdd")}
              </Button>
            </div>

            {#if defaultIgnorePatterns.length > 0}
              <div class="chip-list">
                {#each defaultIgnorePatterns as pattern (pattern)}
                  <span class="pattern-chip mono">
                    <span>{pattern}</span>
                    <button
                      type="button"
                      class="chip-remove"
                      aria-label={pattern}
                      
                      onclick={() => void handleRemoveIgnorePattern(pattern)}
                    >
                      ×
                    </button>
                  </span>
                {/each}
              </div>
            {:else}
              <p class="muted-note">{i18n.t("settings.filtersCard.ignoreEmpty")}</p>
            {/if}
          </div>

          <div class="setting-row">
            <div class="setting-copy">
              <span class="setting-label" id="filter-case-label">
                {i18n.t("settings.filtersCard.caseInsensitiveLabel")}
              </span>
              <p class="setting-hint">{i18n.t("settings.filtersCard.caseInsensitiveHint")}</p>
            </div>
            <div class="setting-control">
              <button
                type="button"
                role="switch"
                aria-checked={defaultIgnoreCaseInsensitive}
                aria-labelledby="filter-case-label"
                class="toggle-switch"
                class:is-on={defaultIgnoreCaseInsensitive}
                
                onclick={() =>
                  void savePatch({
                    default_ignore_case_insensitive: !defaultIgnoreCaseInsensitive,
                  })}
              >
                <span class="toggle-thumb" aria-hidden="true"></span>
              </button>
            </div>
          </div>
        </div>
      </Card>
  </section>

  <section
    id="settings-diff"
    class="category-section"
    aria-label={i18n.t("settings.categories.diff")}
    bind:this={sectionEls.diff}
  >
      <div class="category-eyebrow">
        <span class="category-tag">{i18n.t("settings.categories.diff")}</span>
      </div>
      <Card
        title={i18n.t("settings.diffCard.title")}
        subtitle={i18n.t("settings.diffCard.subtitle")}
      >
      <div class="setting-rows">
        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-label">{i18n.t("settings.diffCard.viewModeLabel")}</span>
            <p class="setting-hint">{i18n.t("settings.diffCard.viewModeHint")}</p>
          </div>
          <div class="setting-control">
            <div
              class="segmented"
              role="radiogroup"
              aria-label={i18n.t("settings.diffCard.viewModeLabel")}
            >
              <button
                type="button"
                role="radio"
                aria-checked={diffViewMode === "unified"}
                class="segment-btn"
                class:is-active={diffViewMode === "unified"}
                
                onclick={() => void savePatch({ diff_view_mode: "unified" })}
              >
                {i18n.t("settings.diffCard.modeUnified")}
              </button>
              <button
                type="button"
                role="radio"
                aria-checked={diffViewMode === "side_by_side"}
                class="segment-btn"
                class:is-active={diffViewMode === "side_by_side"}
                
                onclick={() => void savePatch({ diff_view_mode: "side_by_side" })}
              >
                {i18n.t("settings.diffCard.modeSideBySide")}
              </button>
            </div>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-label" id="diff-hide-unchanged-label">
              {i18n.t("settings.diffCard.hideUnchangedLabel")}
            </span>
            <p class="setting-hint">{i18n.t("settings.diffCard.hideUnchangedHint")}</p>
          </div>
          <div class="setting-control">
            <button
              type="button"
              role="switch"
              aria-checked={diffHideUnchanged}
              aria-labelledby="diff-hide-unchanged-label"
              class="toggle-switch"
              class:is-on={diffHideUnchanged}
              
              onclick={() => void savePatch({ diff_hide_unchanged: !diffHideUnchanged })}
            >
              <span class="toggle-thumb" aria-hidden="true"></span>
            </button>
          </div>
        </div>

        <div class="setting-row is-stacked">
          <div class="setting-copy">
            <span class="setting-label">{i18n.t("settings.diffCard.maxRecentLabel")}</span>
            <p class="setting-hint">{i18n.t("settings.diffCard.maxRecentHint")}</p>
          </div>
          <div class="slider-row">
            <input
              type="range"
              class="range-input"
              min="0"
              max="100"
              step="1"
              aria-label={i18n.t("settings.diffCard.maxRecentLabel")}
              value={displayMaxRecent}
              oninput={(event) => {
                draftMaxRecent = Math.max(
                  0,
                  Math.min(100, Number((event.currentTarget as HTMLInputElement).value)),
                );
              }}
              onchange={(event) => {
                const next = Math.max(
                  0,
                  Math.min(100, Number((event.currentTarget as HTMLInputElement).value)),
                );
                draftMaxRecent = null;
                void savePatch({ max_recent_files: next });
              }}
            />
            <span class="value-pill mono">{i18n.formatNumber(displayMaxRecent)}</span>
          </div>
        </div>
      </div>
    </Card>
  </section>

  <section
    id="settings-notifications"
    class="category-section"
    aria-label={i18n.t("settings.categories.notifications")}
    bind:this={sectionEls.notifications}
  >
      <div class="category-eyebrow">
        <span class="category-tag">{i18n.t("settings.categories.notifications")}</span>
      </div>
      <Card
        title={i18n.t("settings.notificationsCard.title")}
        subtitle={i18n.t("settings.notificationsCard.subtitle")}
      >
      {#snippet actions()}
        {#if notifPermission && notifPermission.supported && !notifPermission.granted}
          {#if notifPermission.permission === "denied"}
            <Badge tone="danger">{i18n.t("settings.notificationsCard.permissionDenied")}</Badge>
          {:else}
            <Button
              variant="secondary"
              size="sm"
              onclick={() => void settings.requestPermission()}
            >
              {i18n.t("settings.notificationsCard.requestPermission")}
            </Button>
          {/if}
        {/if}
        <Button
          variant="secondary"
          size="sm"
          loading={sendingTestNotification}
          disabled={sendingTestNotification}
          onclick={() => void handleSendTestNotification()}
        >
          {i18n.t("settings.notificationsCard.testAction")}
        </Button>
      {/snippet}

      <div class="setting-rows">
        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-label" id="notif-enabled-label">
              {i18n.t("settings.notificationsCard.enabledLabel")}
            </span>
            <p class="setting-hint">{i18n.t("settings.notificationsCard.enabledHint")}</p>
          </div>
          <div class="setting-control">
            <button
              type="button"
              role="switch"
              aria-checked={notif.enabled}
              aria-labelledby="notif-enabled-label"
              class="toggle-switch"
              class:is-on={notif.enabled}
              
              onclick={() => void saveNotifPatch({ enabled: !notif.enabled })}
            >
              <span class="toggle-thumb" aria-hidden="true"></span>
            </button>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-label" id="notif-unfocused-label">
              {i18n.t("settings.notificationsCard.onlyUnfocusedLabel")}
            </span>
            <p class="setting-hint">{i18n.t("settings.notificationsCard.onlyUnfocusedHint")}</p>
          </div>
          <div class="setting-control">
            <button
              type="button"
              role="switch"
              aria-checked={notif.only_when_unfocused}
              aria-labelledby="notif-unfocused-label"
              class="toggle-switch"
              class:is-on={notif.only_when_unfocused}
              disabled={!notif.enabled}
              onclick={() =>
                void saveNotifPatch({ only_when_unfocused: !notif.only_when_unfocused })}
            >
              <span class="toggle-thumb" aria-hidden="true"></span>
            </button>
          </div>
        </div>

        <div class="setting-row">
          <div class="setting-copy">
            <span class="setting-label" id="notif-error-label">
              {i18n.t("settings.notificationsCard.onErrorLabel")}
            </span>
            <p class="setting-hint">{i18n.t("settings.notificationsCard.onErrorHint")}</p>
          </div>
          <div class="setting-control">
            <button
              type="button"
              role="switch"
              aria-checked={notif.notify_on_error}
              aria-labelledby="notif-error-label"
              class="toggle-switch"
              class:is-on={notif.notify_on_error}
              disabled={!notif.enabled}
              onclick={() => void saveNotifPatch({ notify_on_error: !notif.notify_on_error })}
            >
              <span class="toggle-thumb" aria-hidden="true"></span>
            </button>
          </div>
        </div>

        <div class="setting-row is-stacked">
          <div class="setting-row-head">
            <div class="setting-copy">
              <span class="setting-label">{i18n.t("settings.notificationsCard.minDurationLabel")}</span>
              <p class="setting-hint">{i18n.t("settings.notificationsCard.minDurationHint")}</p>
            </div>
            <div class="preset-pills">
              {#each DURATION_PRESETS_SEC as sec (sec)}
                <button
                  type="button"
                  class="pill-btn mono"
                  class:is-active={displayMinDurationSec === sec}
                  disabled={!notif.enabled}
                  onclick={() => {
                    draftMinDurationSec = null;
                    void saveNotifPatch({ min_duration_ms: sec * 1000 });
                  }}
                >
                  {sec}s
                </button>
              {/each}
            </div>
          </div>
          <div class="slider-row">
            <input
              type="range"
              class="range-input"
              min="0"
              max="120"
              step="1"
              aria-label={i18n.t("settings.notificationsCard.minDurationLabel")}
              disabled={!notif.enabled}
              value={Math.min(120, displayMinDurationSec)}
              oninput={(event) => {
                draftMinDurationSec = Math.max(
                  0,
                  Number((event.currentTarget as HTMLInputElement).value),
                );
              }}
              onchange={(event) => {
                const sec = Math.max(
                  0,
                  Number((event.currentTarget as HTMLInputElement).value),
                );
                draftMinDurationSec = null;
                void saveNotifPatch({ min_duration_ms: sec * 1000 });
              }}
            />
            <span class="value-pill mono">{displayMinDurationSec}s</span>
          </div>
        </div>
      </div>
    </Card>
  </section>
</div>

<style>
  .settings-sticky-header {
    position: sticky;
    top: 0;
    z-index: 20;
    margin: calc(var(--space-5) * -1) calc(clamp(var(--space-5), 2vw, var(--space-8)) * -1)
      var(--space-5);
    padding: var(--space-5) clamp(var(--space-5), 2vw, var(--space-8)) var(--space-3);
    background-color: var(--bg-canvas);
    border-bottom: 1px solid var(--border-subtle);
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .settings-sticky-header.is-scrolled {
    background-color: var(--bg-glass);
    backdrop-filter: var(--blur-glass);
    -webkit-backdrop-filter: var(--blur-glass);
    border-bottom-color: var(--border-glass);
    box-shadow: var(--shadow-sm);
  }

  .settings-sticky-header :global(.section-header) {
    margin-bottom: var(--space-3);
  }

  .category-bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .category-tab {
    padding: 6px 12px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast);
  }

  .category-tab:hover {
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .category-tab.is-active {
    border-color: var(--accent-border);
    background-color: var(--accent-soft);
    color: var(--accent-text);
    font-weight: 600;
  }

  .settings-stack {
    display: block;
    width: 100%;
    flex: 0 0 auto;
  }

  .category-section {
    display: block;
  }

  .category-section + .category-section {
    margin-top: var(--space-5);
  }

  .category-eyebrow {
    display: flex;
    align-items: center;
    margin-bottom: var(--space-2);
  }

  .category-tag {
    font-size: 0.6875rem;
    font-weight: 650;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-muted);
    padding-left: 2px;
  }

  .setting-rows {
    display: block;
  }

  .setting-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-3);
    padding: var(--space-3) 0;
    border-bottom: 1px solid var(--border-subtle);
  }

  .setting-row.is-stacked {
    display: block;
  }

  .setting-row.is-stacked > :global(* + *) {
    margin-top: var(--space-2);
  }

  .setting-row.is-stacked > .setting-copy {
    min-width: 0;
  }

  .setting-row:first-child {
    padding-top: 0;
  }

  .setting-row:last-child {
    padding-bottom: 0;
    border-bottom: none;
  }

  .setting-row-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .setting-copy {
    min-width: 180px;
    flex: 1 1 220px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .setting-label-row {
    display: inline-flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
  }

  .setting-label {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .setting-hint {
    font-size: var(--text-xs);
    color: var(--text-muted);
    line-height: 1.4;
  }

  .setting-control {
    flex-shrink: 0;
  }

  .toggle-switch {
    position: relative;
    width: 42px;
    height: 24px;
    padding: 2px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border-default);
    background-color: var(--bg-subtle);
    display: inline-flex;
    align-items: center;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast);
  }

  .toggle-switch:hover:not(:disabled) {
    border-color: var(--border-strong);
  }

  .toggle-switch.is-on {
    background-color: var(--accent);
    border-color: var(--accent);
  }

  .toggle-switch:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .toggle-thumb {
    width: 18px;
    height: 18px;
    border-radius: var(--radius-full);
    background-color: var(--bg-surface);
    box-shadow: var(--shadow-xs);
    transform: translateX(0);
    transition: transform var(--transition-fast);
  }

  .toggle-switch.is-on .toggle-thumb {
    background-color: var(--text-inverse);
    transform: translateX(18px);
  }

  .segmented {
    display: inline-flex;
    padding: 2px;
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    gap: 2px;
  }

  .segment-btn {
    padding: 5px 10px;
    border: none;
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    white-space: nowrap;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
  }

  .segment-btn:hover:not(:disabled) {
    color: var(--text-primary);
  }

  .segment-btn.is-active {
    background-color: var(--bg-surface);
    color: var(--text-primary);
    box-shadow: var(--shadow-xs);
    font-weight: 600;
  }

  .segment-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .select-wrap {
    position: relative;
    display: inline-flex;
    align-items: center;
  }

  .select-input {
    appearance: none;
    -webkit-appearance: none;
    height: 34px;
    padding: 0 32px 0 var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-subtle);
    color: var(--text-primary);
    font-size: var(--text-xs);
    font-weight: 500;
    cursor: pointer;
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast);
  }

  .select-input:hover {
    border-color: var(--border-strong);
    background-color: var(--bg-hover);
  }

  .select-input:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .select-input option {
    background-color: var(--bg-surface);
    color: var(--text-primary);
  }

  .select-chevron {
    position: absolute;
    right: 10px;
    width: 14px;
    height: 14px;
    color: var(--text-secondary);
    pointer-events: none;
  }

  .preset-pills {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .pill-btn {
    padding: 3px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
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
    font-weight: 600;
  }

  .pill-btn:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .slider-row {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .range-input {
    flex: 1 1 auto;
    width: 100%;
    accent-color: var(--accent);
    cursor: pointer;
  }

  .range-input:disabled {
    opacity: 0.55;
    cursor: not-allowed;
  }

  .value-pill {
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    background-color: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--text-primary);
    font-size: var(--text-xs);
    font-weight: 600;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }

  .dir-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
  }

  .dir-display {
    flex: 1 1 auto;
    min-width: 0;
    overflow: hidden;
  }

  .dir-actions {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    flex-shrink: 0;
  }

  .path-code {
    display: block;
    font-size: var(--text-xs);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .muted,
  .muted-note {
    font-size: var(--text-xs);
    color: var(--text-muted);
  }

  .input-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }

  .text-input {
    flex: 1 1 auto;
    min-width: 0;
    height: 34px;
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-canvas);
    color: var(--text-primary);
    font-size: var(--text-xs);
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast);
  }

  .text-input::placeholder {
    color: var(--text-muted);
  }

  .text-input:focus {
    outline: none;
    border-color: var(--accent);
    background-color: var(--bg-surface);
    box-shadow: var(--focus-ring);
  }

  .chip-list {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .pattern-chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-default);
    background-color: var(--bg-subtle);
    color: var(--text-primary);
    font-size: var(--text-xs);
  }

  .chip-remove {
    border: none;
    background: transparent;
    color: var(--text-muted);
    padding: 0 2px;
    font-size: var(--text-sm);
    line-height: 1;
  }

  .chip-remove:hover:not(:disabled) {
    color: var(--tone-danger);
  }
</style>
