<script lang="ts">
  import {
    getDefaultThemeId,
    resolveThemeFonts,
    type ThemeAppearance,
    type ThemeDefinition,
  } from "../../themes";
  import { getAppStores } from "../../stores";
  import Badge from "./Badge.svelte";

  interface Props {
    appearance?: ThemeAppearance | "both";
  }

  let { appearance = "both" }: Props = $props();

  const { i18n, settings, theme, workspace } = getAppStores();

  const groups = $derived.by(() => {
    const mapPreset = (
      preset: ThemeDefinition,
      selectedId: string,
      defaultId: string,
    ) => ({
      preset,
      selected: selectedId === preset.id,
      isDefault: preset.id === defaultId,
      fonts: resolveThemeFonts(preset, theme.activeFont),
      name: getThemeName(preset),
      description: getThemeDescription(preset),
    });

    const items: Array<{
      appearance: ThemeAppearance;
      isDark: boolean;
      presets: ThemeDefinition[];
      cards: ReturnType<typeof mapPreset>[];
      isActiveMode: boolean;
      groupLabel: string;
      switchLabel: string;
    }> = [];

    if (appearance === "both" || appearance === "light") {
      const defaultId = getDefaultThemeId("light");
      const selectedId = theme.lightTheme.id;
      items.push({
        appearance: "light",
        isDark: false,
        presets: theme.lightThemes,
        cards: theme.lightThemes.map((preset) => mapPreset(preset, selectedId, defaultId)),
        isActiveMode: theme.resolved === "light",
        groupLabel: i18n.t("theme.lightGroupLabel"),
        switchLabel: i18n.t("theme.switchToLight"),
      });
    }

    if (appearance === "both" || appearance === "dark") {
      const defaultId = getDefaultThemeId("dark");
      const selectedId = theme.darkTheme.id;
      items.push({
        appearance: "dark",
        isDark: true,
        presets: theme.darkThemes,
        cards: theme.darkThemes.map((preset) => mapPreset(preset, selectedId, defaultId)),
        isActiveMode: theme.resolved === "dark",
        groupLabel: i18n.t("theme.darkGroupLabel"),
        switchLabel: i18n.t("theme.switchToDark"),
      });
    }

    return items;
  });

  function getThemeName(preset: ThemeDefinition): string {
    return preset.nameKey ? i18n.t(preset.nameKey) : preset.name;
  }

  function getThemeDescription(preset: ThemeDefinition): string | undefined {
    return preset.descriptionKey ? i18n.t(preset.descriptionKey) : preset.description;
  }

  async function selectPreset(groupAppearance: ThemeAppearance, presetId: string) {
    const ok = await theme.setThemeForAppearance(groupAppearance, presetId);
    if (!ok && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("theme.saveErrorTitle"),
        message: settings.error,
      });
    }
  }

  async function activateAppearanceMode(target: ThemeAppearance) {
    const ok = await theme.setMode(target);
    if (!ok && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("theme.saveErrorTitle"),
        message: settings.error,
      });
    }
  }

  function handleRadioKeydown(
    event: KeyboardEvent,
    groupAppearance: ThemeAppearance,
    presets: readonly ThemeDefinition[],
    currentIndex: number,
  ) {
    let nextIndex: number | null = null;
    if (event.key === "ArrowRight" || event.key === "ArrowDown") {
      nextIndex = (currentIndex + 1) % presets.length;
    } else if (event.key === "ArrowLeft" || event.key === "ArrowUp") {
      nextIndex = (currentIndex - 1 + presets.length) % presets.length;
    } else if (event.key === "Home") {
      nextIndex = 0;
    } else if (event.key === "End") {
      nextIndex = presets.length - 1;
    }

    if (nextIndex === null) {
      return;
    }

    event.preventDefault();
    const targetPreset = presets[nextIndex];
    void selectPreset(groupAppearance, targetPreset.id);

    const group = (event.currentTarget as HTMLElement | null)?.parentElement;
    const buttons = group?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
    buttons?.[nextIndex]?.focus();
  }
</script>

<div class="theme-selector">
  {#each groups as group (group.appearance)}
    <div class="theme-group">
      <div class="group-header">
        <div class="group-title-row">
          <span class="group-icon" aria-hidden="true">
            {#if group.isDark}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                <path d="M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z" />
              </svg>
            {:else}
              <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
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
            {/if}
          </span>
          <span class="group-title">{group.groupLabel}</span>
          {#if group.isActiveMode}
            <Badge tone="info" dot>{i18n.t("theme.activeNowBadge")}</Badge>
          {/if}
        </div>

        {#if !group.isActiveMode}
          <button
            type="button"
            class="activate-mode-btn"
            onclick={() => void activateAppearanceMode(group.appearance)}
          >
            {group.switchLabel}
          </button>
        {/if}
      </div>

      <div
        class="preset-grid"
        role="radiogroup"
        aria-label={group.groupLabel}
      >
        {#each group.cards as card, index (card.preset.id)}
          <button
            type="button"
            role="radio"
            aria-checked={card.selected}
            tabindex={card.selected ? 0 : -1}
            class={["preset-card", card.selected && "is-selected"]}
            onclick={() => void selectPreset(group.appearance, card.preset.id)}
            onkeydown={(event) =>
              handleRadioKeydown(event, group.appearance, group.presets, index)}
          >
            <div
              class="preview-frame"
              aria-hidden="true"
              style:background-color={card.preset.preview.canvas}
              style:border-color={card.preset.preview.border}
              style:font-family={card.fonts.sans}
            >
              <div
                class="preview-sidebar"
                style:background-color={card.preset.preview.surface}
                style:border-right-color={card.preset.preview.border}
              >
                <span
                  class="preview-brand"
                  style:background-color={card.preset.preview.accent}
                ></span>
                <span
                  class="preview-nav-item is-active"
                  style:background-color={card.preset.tokens.accentSoft}
                ></span>
                <span
                  class="preview-nav-item"
                  style:background-color={card.preset.preview.subtle}
                ></span>
                <span
                  class="preview-nav-item"
                  style:background-color={card.preset.preview.subtle}
                ></span>
              </div>

              <div class="preview-main">
                <div
                  class="preview-card"
                  style:background-color={card.preset.preview.surface}
                  style:border-color={card.preset.preview.border}
                >
                  <div class="preview-card-top">
                    <span class="preview-sample" style:color={card.preset.preview.text}>Aa</span>
                    <span
                      class="preview-accent-pill"
                      style:background-color={card.preset.preview.accent}
                    ></span>
                  </div>
                  <div class="preview-lines">
                    <span
                      class="preview-line is-primary"
                      style:background-color={card.preset.preview.text}
                    ></span>
                    <span
                      class="preview-line is-muted"
                      style:background-color={card.preset.preview.muted}
                    ></span>
                  </div>
                </div>

                <div class="preview-dots">
                  <span class="preview-dot" style:background-color={card.preset.preview.accent}></span>
                  <span class="preview-dot" style:background-color={card.preset.preview.success}></span>
                  <span class="preview-dot" style:background-color={card.preset.preview.warning}></span>
                  <span class="preview-dot" style:background-color={card.preset.preview.danger}></span>
                </div>
              </div>
            </div>

            <div class="preset-meta">
              <div class="preset-head">
                <span class="preset-name">{card.name}</span>
                <span class="preset-badges">
                  {#if card.isDefault}
                    <span class="default-tag">{i18n.t("theme.defaultBadge")}</span>
                  {/if}
                  {#if card.selected}
                    <span class="selected-check" aria-hidden="true">
                      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round">
                        <polyline points="20 6 9 17 4 12" />
                      </svg>
                    </span>
                  {/if}
                </span>
              </div>
              {#if card.description}
                <p class="preset-desc">{card.description}</p>
              {/if}
            </div>
          </button>
        {/each}
      </div>
    </div>
  {/each}
</div>

<style>
  .theme-selector {
    display: block;
  }

  .theme-group {
    display: block;
  }

  .theme-group + .theme-group {
    margin-top: var(--space-4);
  }

  .group-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--space-2);
    margin-bottom: var(--space-2);
  }

  .group-title-row {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }

  .group-icon {
    width: 14px;
    height: 14px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: var(--text-muted);
    flex-shrink: 0;
  }

  .group-icon :global(svg) {
    width: 14px;
    height: 14px;
    display: block;
  }

  .group-title {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-secondary);
  }

  .activate-mode-btn {
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
    border-radius: var(--radius-sm);
    padding: 3px 8px;
    font-size: 0.6875rem;
    font-weight: 500;
    line-height: 1.3;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      color var(--transition-fast);
  }

  .activate-mode-btn:hover {
    background-color: var(--bg-hover);
    border-color: var(--border-strong);
    color: var(--text-primary);
  }

  .preset-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    grid-auto-rows: max-content;
    align-content: start;
    gap: var(--space-3);
  }

  .preset-card {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding: var(--space-2);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    text-align: left;
    transition:
      border-color var(--transition-fast),
      background-color var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .preset-card:hover:not(.is-selected) {
    border-color: var(--border-strong);
    background-color: var(--bg-hover);
  }

  .preset-card.is-selected {
    border-color: var(--accent);
    background-color: var(--accent-soft);
    box-shadow: 0 0 0 1px var(--accent-border);
  }

  .preview-frame {
    width: 100%;
    height: 68px;
    border-radius: var(--radius-sm);
    border: 1px solid transparent;
    overflow: hidden;
    display: grid;
    grid-template-columns: 34px minmax(0, 1fr);
    box-shadow: var(--shadow-xs);
  }

  .preview-sidebar {
    padding: 6px;
    border-right: 1px solid transparent;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .preview-brand {
    width: 12px;
    height: 12px;
    border-radius: 3px;
    margin-bottom: 2px;
  }

  .preview-nav-item {
    width: 100%;
    height: 6px;
    border-radius: 3px;
  }

  .preview-nav-item.is-active {
    width: 100%;
  }

  .preview-main {
    padding: 6px 8px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 6px;
    min-width: 0;
  }

  .preview-card {
    padding: 6px 7px;
    border-radius: 5px;
    border: 1px solid transparent;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .preview-card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .preview-sample {
    font-size: 0.75rem;
    font-weight: 700;
    line-height: 1;
    letter-spacing: -0.02em;
  }

  .preview-accent-pill {
    width: 24px;
    height: 6px;
    border-radius: 9999px;
  }

  .preview-lines {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .preview-line {
    height: 3.5px;
    border-radius: 9999px;
  }

  .preview-line.is-primary {
    width: 72%;
    opacity: 0.75;
  }

  .preview-line.is-muted {
    width: 48%;
    opacity: 0.55;
  }

  .preview-dots {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .preview-dot {
    width: 6px;
    height: 6px;
    border-radius: 9999px;
  }

  .preset-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0 2px 2px;
    min-width: 0;
  }

  .preset-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-width: 0;
  }

  .preset-name {
    font-size: var(--text-xs);
    font-weight: 600;
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .preset-badges {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex-shrink: 0;
  }

  .default-tag {
    padding: 1px 6px;
    border-radius: var(--radius-full);
    background-color: var(--bg-surface);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 0.625rem;
    font-weight: 600;
    line-height: 1.4;
  }

  .selected-check {
    width: 16px;
    height: 16px;
    border-radius: var(--radius-full);
    background-color: var(--accent);
    color: var(--text-inverse);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .selected-check :global(svg) {
    width: 10px;
    height: 10px;
    display: block;
  }

  .preset-desc {
    font-size: 0.6875rem;
    color: var(--text-muted);
    line-height: 1.35;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
</style>
