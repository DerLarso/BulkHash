<script lang="ts">
  import { PRIMARY_NAV_ITEMS, SECONDARY_NAV_ITEMS } from "../../navigation";
  import { isMacPlatform } from "../../shortcuts";
  import { getAppStores } from "../../stores";
  import type { AppSection } from "../../types";

  interface Props {
    activeSection: AppSection;
  }

  let { activeSection }: Props = $props();

  const { app, i18n, shortcuts, workspace } = getAppStores();

  const collapsed = $derived(app.sidebarCollapsed);
  const isMac = $derived(isMacPlatform(app.info?.platform.os));

  function shortcutHintFor(section: AppSection): string {
    return shortcuts.formatForDisplay(`nav.${section}`, i18n.locale, isMac);
  }

  function formatTooltip(label: string, hint: string): string {
    return hint ? `${label} (${hint})` : label;
  }

  const toggleHint = $derived(shortcuts.formatForDisplay("ui.toggleSidebar", i18n.locale, isMac));

  function toggleCollapsed() {
    app.toggleSidebar();
  }

  function badgeCountFor(section: AppSection): number {
    switch (section) {
      case "scanner":
        return workspace.activeScans.length;
      case "explorer":
        return workspace.loadedSnapshots.length;
      case "diff":
        return workspace.loadedDiffs.length;
      default:
        return 0;
    }
  }
</script>

{#snippet sectionIcon(section: AppSection)}
  {#if section === "dashboard"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <rect x="3" y="3" width="7" height="7" rx="1.5" />
      <rect x="14" y="3" width="7" height="7" rx="1.5" />
      <rect x="14" y="14" width="7" height="7" rx="1.5" />
      <rect x="3" y="14" width="7" height="7" rx="1.5" />
    </svg>
  {:else if section === "scanner"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M3 7V5a2 2 0 0 1 2-2h2" />
      <path d="M17 3h2a2 2 0 0 1 2 2v2" />
      <path d="M21 17v2a2 2 0 0 1-2 2h-2" />
      <path d="M7 21H5a2 2 0 0 1-2-2v-2" />
      <path d="M7 12h10" />
    </svg>
  {:else if section === "explorer"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M4 20h16a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.93a2 2 0 0 1-1.66-.9l-.82-1.2A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13c0 1.1.9 2 2 2Z" />
    </svg>
  {:else if section === "diff"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <circle cx="6" cy="6" r="3" />
      <circle cx="18" cy="18" r="3" />
      <path d="M13 6h3a2 2 0 0 1 2 2v7" />
      <path d="M11 18H8a2 2 0 0 1-2-2V9" />
    </svg>
  {:else if section === "monitor"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <polyline points="22 12 18 12 15 21 9 3 6 12 2 12" />
    </svg>
  {:else}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
      <circle cx="12" cy="12" r="3" />
    </svg>
  {/if}
{/snippet}

<div class={["sidebar", { "is-collapsed": collapsed }]}>
  <a href="/" class="brand-header" title={app.appName}>
    <span class="icon-slot" aria-hidden="true">
      <span class="brand-mark">#</span>
    </span>
    <span class="fade-slot brand-copy">
      <span class="brand-name">{app.appName}</span>
      <span class="brand-version mono">v{app.appVersion}</span>
    </span>
  </a>

  <nav class="nav-scroll" aria-label={i18n.t("nav.ariaLabel")}>
    <ul class="nav-list">
      {#each PRIMARY_NAV_ITEMS as item (item.id)}
        {const active = $derived(activeSection === item.id)}
        {const label = $derived(i18n.t(item.labelKey))}
        {const hint = $derived(shortcutHintFor(item.id))}
        {const count = $derived(badgeCountFor(item.id))}
        <li>
          <a
            href={item.href}
            class={["nav-link", { "is-active": active }]}
            aria-current={active ? "page" : undefined}
            title={collapsed ? formatTooltip(label, hint) : hint || undefined}
            aria-label={label}
          >
            <span class="icon-slot">
              {@render sectionIcon(item.id)}
            </span>
            <span class="fade-slot nav-label">{label}</span>
            {#if count > 0}
              <span class="fade-slot nav-count mono" aria-hidden="true">{count}</span>
            {/if}
          </a>
        </li>
      {/each}
    </ul>
  </nav>

  <div class="sidebar-footer">
    <ul class="nav-list">
      {#each SECONDARY_NAV_ITEMS as item (item.id)}
        {const active = $derived(activeSection === item.id)}
        {const label = $derived(i18n.t(item.labelKey))}
        {const hint = $derived(shortcutHintFor(item.id))}
        <li>
          <a
            href={item.href}
            class={["nav-link", { "is-active": active }]}
            aria-current={active ? "page" : undefined}
            title={collapsed ? formatTooltip(label, hint) : hint || undefined}
            aria-label={label}
          >
            <span class="icon-slot">
              {@render sectionIcon(item.id)}
            </span>
            <span class="fade-slot nav-label">{label}</span>
          </a>
        </li>
      {/each}
    </ul>

    <button
      type="button"
      class="collapse-btn"
      aria-expanded={!collapsed}
      aria-label={collapsed ? i18n.t("nav.expand") : i18n.t("nav.collapse")}
      title={formatTooltip(collapsed ? i18n.t("nav.expand") : i18n.t("nav.collapse"), toggleHint)}
      onclick={toggleCollapsed}
    >
      <span class="icon-slot chevron" aria-hidden="true">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <path d="m15 18-6-6 6-6" />
        </svg>
      </span>
      <span class="fade-slot nav-label">
        {collapsed ? i18n.t("nav.expand") : i18n.t("nav.collapse")}
      </span>
    </button>
  </div>
</div>

<style>
  .sidebar {
    --sidebar-expanded-w: 224px;
    --sidebar-collapsed-w: 64px;
    --sidebar-pad-x: 8px;
    /* Fixed 48px slot = 64px collapsed width - 2 * 8px padding:
       every icon stays permanently centered at x = 32px with zero jump. */
    --icon-slot-w: calc(var(--sidebar-collapsed-w) - 2 * var(--sidebar-pad-x));

    width: var(--sidebar-expanded-w);
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background-color: var(--bg-surface);
    transition: width 220ms cubic-bezier(0.2, 0, 0, 1);
    will-change: width;
    user-select: none;
  }

  .sidebar.is-collapsed {
    width: var(--sidebar-collapsed-w);
  }

  .brand-header {
    height: 52px;
    padding: 0 var(--sidebar-pad-x);
    display: flex;
    align-items: center;
    border-bottom: 1px solid var(--border-subtle);
    text-decoration: none;
    color: inherit;
    flex-shrink: 0;
    overflow: hidden;
  }

  .icon-slot {
    width: var(--icon-slot-w);
    height: 100%;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }

  .icon-slot :global(svg) {
    width: 18px;
    height: 18px;
    display: block;
  }

  .brand-mark {
    width: 26px;
    height: 26px;
    border-radius: var(--radius-sm);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-family: var(--font-mono);
    font-size: var(--text-sm);
    font-weight: 700;
    background-color: var(--accent);
    color: var(--text-inverse);
    flex-shrink: 0;
  }

  .fade-slot {
    opacity: 1;
    transform: translateX(0);
    transition:
      opacity 150ms ease,
      transform 180ms cubic-bezier(0.2, 0, 0, 1);
  }

  .sidebar.is-collapsed .fade-slot {
    opacity: 0;
    transform: translateX(-6px);
    pointer-events: none;
  }

  .brand-copy {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
    white-space: nowrap;
  }

  .brand-name {
    font-size: var(--text-sm);
    font-weight: 650;
    letter-spacing: -0.015em;
    color: var(--text-primary);
  }

  .brand-version {
    font-size: 0.6875rem;
    color: var(--text-muted);
  }

  .nav-scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    padding: var(--space-3) var(--sidebar-pad-x);
  }

  .nav-list {
    list-style: none;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .nav-link,
  .collapse-btn {
    position: relative;
    width: 100%;
    height: 38px;
    padding: 0;
    border-radius: var(--radius-md);
    border: 1px solid transparent;
    display: flex;
    align-items: center;
    overflow: hidden;
    text-decoration: none;
    background: transparent;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    font-weight: 500;
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast),
      border-color var(--transition-fast);
  }

  .nav-link:hover,
  .collapse-btn:hover {
    background-color: var(--bg-hover);
    color: var(--text-primary);
  }

  .nav-link.is-active {
    background-color: var(--accent-soft);
    color: var(--accent-text);
    font-weight: 600;
  }

  .nav-link.is-active::before {
    content: "";
    position: absolute;
    left: 0;
    top: 8px;
    bottom: 8px;
    width: 3px;
    border-radius: 0 var(--radius-full) var(--radius-full) 0;
    background-color: var(--accent);
  }

  .nav-label {
    flex: 1 1 auto;
    min-width: 0;
    padding-right: var(--space-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
  }

  .nav-count {
    flex-shrink: 0;
    margin-right: var(--space-3);
    min-width: 20px;
    height: 18px;
    padding: 0 6px;
    border-radius: var(--radius-full);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-size: 0.6875rem;
    font-weight: 600;
    background-color: var(--bg-subtle);
    color: var(--text-secondary);
  }

  .nav-link.is-active .nav-count {
    background-color: var(--bg-surface);
    color: var(--accent-text);
  }

  .sidebar-footer {
    flex-shrink: 0;
    padding: var(--space-2) var(--sidebar-pad-x);
    border-top: 1px solid var(--border-subtle);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .collapse-btn {
    color: var(--text-muted);
    font-size: var(--text-xs);
  }

  .chevron :global(svg) {
    transition: transform 220ms cubic-bezier(0.2, 0, 0, 1);
  }

  .sidebar.is-collapsed .chevron :global(svg) {
    transform: rotate(180deg);
  }

  @media (max-width: 720px) {
    .sidebar {
      width: var(--sidebar-collapsed-w);
    }

    .fade-slot {
      opacity: 0;
      pointer-events: none;
    }

    .collapse-btn {
      display: none;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sidebar,
    .fade-slot,
    .chevron :global(svg) {
      transition: none;
    }
  }
</style>
