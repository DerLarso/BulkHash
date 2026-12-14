<script lang="ts">
  import { onMount } from "svelte";
  import { getAppStores } from "../../stores";
  import type { DiffExportFormat, LoadedDiffSummary } from "../../types";
  import { getBaseName } from "../../utils/paths";
  import { Badge, Button, Card } from "../ui";
  import type { MarkdownExportFilterContext } from "./DiffMarkdownExportModal.svelte";

  interface Props {
    /** Active diff session summary to export. */
    diff: LoadedDiffSummary;
    /** Optional active filter/search context passed from `DiffFileTree`. */
    filterContext?: MarkdownExportFilterContext | null;
    /** Callback invoked once the user picks an export format. */
    onSelectFormat: (format: DiffExportFormat) => void;
    /** Close callback for the modal. */
    onClose: () => void;
  }

  let { diff, filterContext = null, onSelectFormat, onClose }: Props = $props();

  const { i18n, shortcuts } = getAppStores();

  const leftName = $derived(
    getBaseName(diff.left_label?.trim() || diff.left_root_name) || diff.left_root_name,
  );
  const rightName = $derived(
    getBaseName(diff.right_label?.trim() || diff.right_root_name) || diff.right_root_name,
  );

  const activeFilterSummary = $derived.by(() => {
    const parts: string[] = [];
    if (filterContext?.statusFilter && filterContext.statusFilter.length > 0) {
      parts.push(filterContext.statusFilter.join(", "));
    }
    if (filterContext?.query?.trim()) {
      parts.push(`"${filterContext.query.trim()}"`);
    }
    if (filterContext?.extension?.trim()) {
      parts.push(`.${filterContext.extension.trim().replace(/^\./, "")}`);
    }
    return parts.join(" · ");
  });

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget) {
      onClose();
    }
  }

  onMount(() => {
    return shortcuts.bind("action.cancel", () => {
      onClose();
      return true;
    });
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="chooser-backdrop" onclick={handleBackdropClick}>
  <div
    class="chooser-modal"
    role="dialog"
    aria-modal="true"
    aria-label={i18n.t("diff.exportChooser.modalAria")}
  >
    <Card
      title={i18n.t("diff.exportChooser.modalTitle")}
      subtitle={`${leftName} → ${rightName}`}
    >
      {#snippet actions()}
        <Button variant="ghost" size="sm" onclick={onClose}>
          {i18n.t("common.close")}
        </Button>
      {/snippet}

      <div class="chooser-body">
        <p class="chooser-lead">{i18n.t("diff.exportChooser.lead")}</p>

        {#if activeFilterSummary}
          <div class="filter-carryover" role="status">
            <Badge tone="info" dot>
              {i18n.t("diff.exportChooser.activeFilterBadge", { filter: activeFilterSummary })}
            </Badge>
          </div>
        {/if}

        <div class="format-grid">
          <button
            type="button"
            class="format-card tone-markdown"
            onclick={() => onSelectFormat("markdown")}
          >
            <div class="format-card-top">
              <span class="format-icon" aria-hidden="true">
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z" />
                  <polyline points="14 2 14 8 20 8" />
                  <line x1="8" x2="16" y1="13" y2="13" />
                  <line x1="8" x2="13" y1="17" y2="17" />
                </svg>
              </span>
              <div class="format-badges">
                <span class="ext-pill mono">{i18n.t("diff.exportChooser.markdownExt")}</span>
                <Badge tone="neutral">{i18n.t("diff.exportChooser.markdownBadge")}</Badge>
              </div>
            </div>
            <strong class="format-title">{i18n.t("diff.exportChooser.markdownTitle")}</strong>
            <span class="format-desc">{i18n.t("diff.exportChooser.markdownDesc")}</span>
          </button>

          <button
            type="button"
            class="format-card tone-html"
            onclick={() => onSelectFormat("html")}
          >
            <div class="format-card-top">
              <span class="format-icon" aria-hidden="true">
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <circle cx="12" cy="12" r="10" />
                  <line x1="2" x2="22" y1="12" y2="12" />
                  <path
                    d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"
                  />
                </svg>
              </span>
              <div class="format-badges">
                <span class="ext-pill mono">{i18n.t("diff.exportChooser.htmlExt")}</span>
                <Badge tone="info">{i18n.t("diff.exportChooser.htmlBadge")}</Badge>
              </div>
            </div>
            <strong class="format-title">{i18n.t("diff.exportChooser.htmlTitle")}</strong>
            <span class="format-desc">{i18n.t("diff.exportChooser.htmlDesc")}</span>
          </button>

          <button
            type="button"
            class="format-card tone-csv"
            onclick={() => onSelectFormat("csv")}
          >
            <div class="format-card-top">
              <span class="format-icon" aria-hidden="true">
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <rect x="3" y="3" width="18" height="18" rx="2" />
                  <line x1="3" x2="21" y1="9" y2="9" />
                  <line x1="3" x2="21" y1="15" y2="15" />
                  <line x1="9" x2="9" y1="3" y2="21" />
                </svg>
              </span>
              <div class="format-badges">
                <span class="ext-pill mono">{i18n.t("diff.exportChooser.csvExt")}</span>
                <Badge tone="success">{i18n.t("diff.exportChooser.csvBadge")}</Badge>
              </div>
            </div>
            <strong class="format-title">{i18n.t("diff.exportChooser.csvTitle")}</strong>
            <span class="format-desc">{i18n.t("diff.exportChooser.csvDesc")}</span>
          </button>

          <button
            type="button"
            class="format-card tone-json"
            onclick={() => onSelectFormat("json")}
          >
            <div class="format-card-top">
              <span class="format-icon" aria-hidden="true">
                <svg
                  viewBox="0 0 24 24"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.9"
                  stroke-linecap="round"
                  stroke-linejoin="round"
                >
                  <path d="M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1" />
                  <path d="M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1" />
                </svg>
              </span>
              <div class="format-badges">
                <span class="ext-pill mono">{i18n.t("diff.exportChooser.jsonExt")}</span>
                <Badge tone="warning">{i18n.t("diff.exportChooser.jsonBadge")}</Badge>
              </div>
            </div>
            <strong class="format-title">{i18n.t("diff.exportChooser.jsonTitle")}</strong>
            <span class="format-desc">{i18n.t("diff.exportChooser.jsonDesc")}</span>
          </button>
        </div>
      </div>
    </Card>
  </div>
</div>

<style>
  .chooser-backdrop {
    position: fixed;
    inset: var(--active-titlebar-height, 0px) 0 0 0;
    z-index: 75;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: color-mix(in srgb, var(--bg-canvas) 58%, transparent);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    animation: chooser-fade-in 140ms ease;
  }

  .chooser-modal {
    width: 100%;
    max-width: 720px;
    max-height: calc(100vh - var(--active-titlebar-height, 0px) - var(--space-10));
    overflow-y: auto;
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-md);
    animation: chooser-scale-in 160ms cubic-bezier(0.2, 0, 0, 1);
  }

  .chooser-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-4);
  }

  .chooser-lead {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-secondary);
    line-height: 1.5;
  }

  .filter-carryover {
    display: flex;
    align-items: center;
  }

  .format-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-3);
  }

  .format-card {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--space-2);
    padding: var(--space-4);
    border-radius: var(--radius-md);
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-subtle);
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
    transition:
      background-color var(--transition-fast),
      border-color var(--transition-fast),
      transform var(--transition-fast),
      box-shadow var(--transition-fast);
  }

  .format-card:hover {
    background-color: var(--bg-hover);
    border-color: var(--accent-border);
    transform: translateY(-1px);
    box-shadow: var(--shadow-sm);
  }

  .format-card:focus-visible {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .format-card-top {
    width: 100%;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }

  .format-icon {
    width: 34px;
    height: 34px;
    border-radius: var(--radius-md);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--border-subtle);
    background-color: var(--bg-surface);
    color: var(--accent);
    flex-shrink: 0;
  }

  .format-card.tone-html .format-icon {
    color: var(--tone-info, var(--accent));
  }

  .format-card.tone-csv .format-icon {
    color: var(--tone-success);
  }

  .format-card.tone-json .format-icon {
    color: var(--tone-warning);
  }

  .format-icon svg {
    width: 18px;
    height: 18px;
  }

  .format-badges {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .ext-pill {
    padding: 2px 7px;
    border-radius: var(--radius-full);
    border: 1px solid var(--border-default);
    background-color: var(--bg-surface);
    color: var(--text-secondary);
    font-size: 0.72rem;
    font-weight: 600;
  }

  .format-title {
    font-size: var(--text-sm);
    font-weight: 600;
    color: var(--text-primary);
  }

  .format-desc {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    line-height: 1.45;
  }

  @media (max-width: 620px) {
    .format-grid {
      grid-template-columns: 1fr;
    }
  }

  @keyframes chooser-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes chooser-scale-in {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.98);
    }
    to {
      opacity: 1;
      transform: translateY(0) scale(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .chooser-backdrop,
    .chooser-modal,
    .format-card {
      animation: none;
      transition: none;
    }
  }
</style>
