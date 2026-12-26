<script lang="ts">
  import {
    DEFAULT_FONT_PRESET_ID,
    type FontPreset,
    type FontPresetCategory,
  } from "../../themes";
  import type { TranslationKey } from "../../i18n";
  import { getAppStores } from "../../stores";

  const { i18n, settings, theme, workspace } = getAppStores();

  const CATEGORY_KEYS: Record<FontPresetCategory, TranslationKey> = {
    sans: "font.category.sans",
    mono: "font.category.mono",
    system: "font.category.system",
  };

  function getFontName(preset: FontPreset): string {
    return preset.nameKey ? i18n.t(preset.nameKey) : preset.name;
  }

  function getFontDescription(preset: FontPreset): string | undefined {
    return preset.descriptionKey ? i18n.t(preset.descriptionKey) : preset.description;
  }

  async function selectFont(fontId: string) {
    const ok = await theme.setFontFamily(fontId);
    if (!ok && settings.error) {
      workspace.notify({
        tone: "danger",
        title: i18n.t("font.saveErrorTitle"),
        message: settings.error,
      });
    }
  }

  function handleRadioKeydown(
    event: KeyboardEvent,
    presets: readonly FontPreset[],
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
    void selectFont(targetPreset.id);

    const group = (event.currentTarget as HTMLElement | null)?.parentElement;
    const buttons = group?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
    buttons?.[nextIndex]?.focus();
  }
  const fontItems = $derived.by(() =>
    theme.fontPresets.map((preset) => ({
      preset,
      selected: theme.activeFont.id === preset.id,
      isDefault: preset.id === DEFAULT_FONT_PRESET_ID,
      name: getFontName(preset),
      description: getFontDescription(preset),
      sampleText: preset.previewSample ?? i18n.t("font.sampleLine"),
      categoryLabel: i18n.t(CATEGORY_KEYS[preset.category]),
    })),
  );
</script>

<div
  class="font-grid"
  role="radiogroup"
  aria-label={i18n.t("font.selectorLabel")}
>
  {#each fontItems as item, index (item.preset.id)}
    <button
      type="button"
      role="radio"
      aria-checked={item.selected}
      tabindex={item.selected ? 0 : -1}
      class={["font-card", item.selected && "is-selected"]}
      onclick={() => void selectFont(item.preset.id)}
      onkeydown={(event) => handleRadioKeydown(event, theme.fontPresets, index)}
    >
      <div class="specimen-box" aria-hidden="true" style:font-family={item.preset.sans}>
        <div class="specimen-head">
          <span class="specimen-glyphs">Aa Bb</span>
          <span class="category-pill">{item.categoryLabel}</span>
        </div>
        <span class="specimen-sample">{item.sampleText}</span>
      </div>

      <div class="preset-meta">
        <div class="preset-head">
          <span class="preset-name" style:font-family={item.preset.sans}>{item.name}</span>
          <span class="preset-badges">
            {#if item.isDefault}
              <span class="default-tag">{i18n.t("theme.defaultBadge")}</span>
            {/if}
            {#if item.selected}
              <span class="selected-check" aria-hidden="true">
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="2.6"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <polyline points="20 6 9 17 4 12" />
                </svg>
              </span>
            {/if}
          </span>
        </div>
        {#if item.description}
          <p class="preset-desc">{item.description}</p>
        {/if}
      </div>
    </button>
  {/each}
</div>

<style>
  .font-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    grid-auto-rows: max-content;
    align-content: start;
    gap: var(--space-3);
  }

  .font-card {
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

  .font-card:hover:not(.is-selected) {
    border-color: var(--border-strong);
    background-color: var(--bg-hover);
  }

  .font-card.is-selected {
    border-color: var(--accent);
    background-color: var(--accent-soft);
    box-shadow: 0 0 0 1px var(--accent-border);
  }

  .specimen-box {
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 6px;
    padding: 9px 10px;
    border-radius: var(--radius-sm);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    box-shadow: var(--shadow-xs);
    min-height: 60px;
  }

  .specimen-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .specimen-glyphs {
    font-size: 1.0625rem;
    font-weight: 650;
    line-height: 1.1;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .category-pill {
    font-family: var(--font-sans);
    padding: 1px 6px;
    border-radius: var(--radius-full);
    background-color: var(--bg-subtle);
    border: 1px solid var(--border-subtle);
    color: var(--text-muted);
    font-size: 0.625rem;
    font-weight: 600;
    line-height: 1.4;
    white-space: nowrap;
  }

  .specimen-sample {
    font-size: 0.6875rem;
    font-weight: 450;
    line-height: 1.3;
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
