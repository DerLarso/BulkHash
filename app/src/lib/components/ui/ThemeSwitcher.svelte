<script lang="ts">
  import type { ThemeMode } from "../../api";
  import type { TranslationKey } from "../../i18n";
  import { getAppStores } from "../../stores";

  type SwitcherVariant = "segmented" | "compact";

  interface Props {
    variant?: SwitcherVariant;
    showLabels?: boolean;
  }

  interface ThemeOption {
    value: ThemeMode;
    labelKey: TranslationKey;
    titleKey: TranslationKey;
  }

  const OPTIONS: readonly ThemeOption[] = [
    { value: "system", labelKey: "theme.system", titleKey: "theme.systemTitle" },
    { value: "light", labelKey: "theme.light", titleKey: "theme.lightTitle" },
    { value: "dark", labelKey: "theme.dark", titleKey: "theme.darkTitle" },
  ];

  let { variant = "segmented", showLabels = true }: Props = $props();

  const { i18n, theme, settings, workspace } = getAppStores();

  const activeOption = $derived(
    OPTIONS.find((option) => option.value === theme.mode) ?? OPTIONS[0],
  );

  const compactTitle = $derived.by(() => {
    if (theme.mode === "system") {
      const resolvedLabel = i18n.t(theme.resolved === "dark" ? "theme.dark" : "theme.light");
      return i18n.t("theme.compactSystemTitle", { resolved: resolvedLabel });
    }
    return i18n.t("theme.compactTitle", { mode: i18n.t(activeOption.labelKey) });
  });

  async function selectMode(mode: ThemeMode) {
    const ok = await theme.setMode(mode);
    if (!ok && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("theme.saveErrorTitle"),
        message: settings.error,
      });
    }
  }

  async function handleCycle() {
    const ok = await theme.cycle();
    if (!ok && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("theme.saveErrorTitle"),
        message: settings.error,
      });
    }
  }

  function handleRadioKeydown(event: KeyboardEvent, currentIndex: number) {
    let nextIndex: number | null = null;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      nextIndex = (currentIndex + 1) % OPTIONS.length;
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      nextIndex = (currentIndex - 1 + OPTIONS.length) % OPTIONS.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = OPTIONS.length - 1;
    }

    if (nextIndex === null) {
      return;
    }

    event.preventDefault();
    const targetOption = OPTIONS[nextIndex];
    void selectMode(targetOption.value);

    const group = (event.currentTarget as HTMLElement | null)?.parentElement;
    const buttons = group?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
    buttons?.[nextIndex]?.focus();
  }
</script>

{#snippet themeIcon(mode: ThemeMode)}
  {#if mode === "system"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <rect x="2" y="3" width="20" height="14" rx="2" />
      <path d="M8 21h8" />
      <path d="M12 17v4" />
    </svg>
  {:else if mode === "light"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="4" />
      <path d="M12 2v2" />
      <path d="M12 20v2" />
      <path d="m4.93 4.93 1.41 1.41" />
      <path d="m17.66 17.66 1.41 1.41" />
      <path d="M2 12h2" />
      <path d="M20 12h2" />
      <path d="m6.34 17.66-1.41 1.41" />
      <path d="m19.07 4.93-1.41 1.41" />
    </svg>
  {:else}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" />
    </svg>
  {/if}
{/snippet}

{#if variant === "compact"}
  <button
    type="button"
    class="compact-btn"
    title={compactTitle}
    aria-label={compactTitle}
    onclick={handleCycle}
  >
    <span class="icon-wrap">
      {@render themeIcon(theme.mode)}
    </span>
    {#if showLabels}
      <span class="compact-label">{i18n.t(activeOption.labelKey)}</span>
    {/if}
  </button>
{:else}
  <div class="segmented" role="radiogroup" aria-label={i18n.t("theme.selectorLabel")}>
    {#each OPTIONS as option, index (option.value)}
      {const active = $derived(theme.mode === option.value)}
      {const optionLabel = $derived(i18n.t(option.labelKey))}
      <button
        type="button"
        role="radio"
        aria-checked={active}
        tabindex={active ? 0 : -1}
        class={["segment", { "is-active": active, "icon-only": !showLabels }]}
        title={i18n.t(option.titleKey)}
        aria-label={optionLabel}
        onclick={() => void selectMode(option.value)}
        onkeydown={(event) => handleRadioKeydown(event, index)}
      >
        <span class="icon-wrap">
          {@render themeIcon(option.value)}
        </span>
        {#if showLabels}
          <span class="segment-label">{optionLabel}</span>
        {/if}
      </button>
    {/each}
  </div>
{/if}

<style>
  .segmented {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border-radius: var(--radius-md);
    background-color: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
  }

  .segment {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 26px;
    padding: 0 9px;
    border: 1px solid transparent;
    border-radius: calc(var(--radius-sm) - 1px);
    background: transparent;
    color: var(--text-muted);
    font-size: var(--text-xs);
    font-weight: 500;
    line-height: 1;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast),
      border-color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .segment.icon-only {
    width: 28px;
    padding: 0;
  }

  .segment:hover:not(.is-active) {
    color: var(--text-primary);
    background-color: var(--bg-hover);
  }

  .segment.is-active {
    background-color: var(--bg-surface);
    color: var(--text-primary);
    border-color: var(--border-subtle);
    box-shadow: var(--shadow-xs);
  }

  .compact-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 var(--space-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: 500;
    box-shadow: var(--shadow-xs);
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast);
  }

  .compact-btn:hover {
    background-color: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .icon-wrap {
    width: 14px;
    height: 14px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .icon-wrap :global(svg) {
    width: 14px;
    height: 14px;
    display: block;
  }

  .segment-label,
  .compact-label {
    white-space: nowrap;
  }
</style>
