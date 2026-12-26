<script lang="ts">
  import type { AppLocale } from "../../api";
  import { LOCALE_METADATA, SUPPORTED_LOCALES } from "../../i18n";
  import { getAppStores } from "../../stores";

  type SwitcherVariant = "segmented" | "compact";

  interface Props {
    variant?: SwitcherVariant;
    /** When `true`, displays native names (`Deutsch` / `English`); otherwise compact codes (`DE` / `EN`). */
    fullNames?: boolean;
  }

  let { variant = "segmented", fullNames = false }: Props = $props();

  const { i18n, settings, workspace } = getAppStores();

  const compactTitle = $derived(
    i18n.t("language.compactTitle", { language: i18n.meta.nativeName }),
  );

  async function selectLocale(locale: AppLocale) {
    const ok = await i18n.setLocale(locale);
    if (!ok && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("language.saveErrorTitle"),
        message: settings.error,
      });
    }
  }

  async function handleToggle() {
    const ok = await i18n.toggle();
    if (!ok && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("language.saveErrorTitle"),
        message: settings.error,
      });
    }
  }

  function handleRadioKeydown(event: KeyboardEvent, currentIndex: number) {
    let nextIndex: number | null = null;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      nextIndex = (currentIndex + 1) % SUPPORTED_LOCALES.length;
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      nextIndex = (currentIndex - 1 + SUPPORTED_LOCALES.length) % SUPPORTED_LOCALES.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = SUPPORTED_LOCALES.length - 1;
    }

    if (nextIndex === null) {
      return;
    }

    event.preventDefault();
    void selectLocale(SUPPORTED_LOCALES[nextIndex]);

    const group = (event.currentTarget as HTMLElement | null)?.parentElement;
    const buttons = group?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
    buttons?.[nextIndex]?.focus();
  }
</script>

{#snippet globeIcon()}
  <svg
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.8"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <circle cx="12" cy="12" r="10" />
    <path d="M12 2a14.5 14.5 0 0 0 0 20 14.5 14.5 0 0 0 0-20" />
    <path d="M2 12h20" />
  </svg>
{/snippet}

{#if variant === "compact"}
  <button
    type="button"
    class="compact-btn"
    title={compactTitle}
    aria-label={compactTitle}
    onclick={handleToggle}
  >
    <span class="icon-wrap">
      {@render globeIcon()}
    </span>
    <span class="label">
      {fullNames ? i18n.meta.nativeName : i18n.meta.shortLabel}
    </span>
  </button>
{:else}
  <div class="segmented" role="radiogroup" aria-label={i18n.t("language.selectorLabel")}>
    <span class="group-icon" aria-hidden="true">
      {@render globeIcon()}
    </span>
    {#each SUPPORTED_LOCALES as localeCode, index (localeCode)}
      {const meta = $derived(LOCALE_METADATA[localeCode])}
      {const active = $derived(i18n.locale === localeCode)}
      <button
        type="button"
        role="radio"
        aria-checked={active}
        tabindex={active ? 0 : -1}
        class={["segment", { "is-active": active }]}
        title={i18n.t("language.switchTo", { language: meta.nativeName })}
        aria-label={meta.nativeName}
        onclick={() => void selectLocale(localeCode)}
        onkeydown={(event) => handleRadioKeydown(event, index)}
      >
        <span class="label">{fullNames ? meta.nativeName : meta.shortLabel}</span>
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

  .group-icon {
    width: 22px;
    height: 22px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .group-icon :global(svg),
  .icon-wrap :global(svg) {
    width: 14px;
    height: 14px;
    display: block;
  }

  .icon-wrap {
    width: 14px;
    height: 14px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .segment {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    height: 26px;
    min-width: 30px;
    padding: 0 8px;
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

  .label {
    white-space: nowrap;
  }
</style>
