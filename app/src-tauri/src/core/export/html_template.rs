//! Embedded standalone CSS and client-side JavaScript assets for `BulkHash` HTML reports.
//!
//! All assets are strictly self-contained (zero external fonts, scripts, or network calls) so
//! exported `.html` files open cleanly offline, over `file://`, or when shared with others.

/// Complete standalone stylesheet for both unlocked report views and the encrypted lock screen.
pub const HTML_REPORT_CSS: &str = r#":root {
  color-scheme: light dark;
  --bg-page: #f5f7fb;
  --bg-surface: #ffffff;
  --bg-subtle: #f1f4f9;
  --bg-hover: #e9eef6;
  --bg-code: #f3f5f9;
  --border: #dde3ee;
  --border-strong: #c5cfdf;
  --text-primary: #111827;
  --text-secondary: #4b5563;
  --text-muted: #6b7280;
  --accent: #2563eb;
  --accent-soft: rgba(37, 99, 235, 0.1);
  --accent-border: rgba(37, 99, 235, 0.35);
  --added: #15803d;
  --added-bg: rgba(22, 163, 74, 0.11);
  --added-border: rgba(22, 163, 74, 0.32);
  --modified: #b45309;
  --modified-bg: rgba(217, 119, 6, 0.12);
  --modified-border: rgba(217, 119, 6, 0.35);
  --removed: #b91c1c;
  --removed-bg: rgba(220, 38, 38, 0.11);
  --removed-border: rgba(220, 38, 38, 0.32);
  --error: #991b1b;
  --error-bg: rgba(220, 38, 38, 0.14);
  --error-border: rgba(220, 38, 38, 0.42);
  --unchanged: #4b5563;
  --unchanged-bg: rgba(107, 114, 128, 0.11);
  --unchanged-border: rgba(107, 114, 128, 0.3);
  --info: #1d4ed8;
  --info-bg: rgba(37, 99, 235, 0.1);
  --info-border: rgba(37, 99, 235, 0.32);
  --shadow-sm: 0 1px 2px rgba(15, 23, 42, 0.05);
  --shadow-md: 0 12px 32px rgba(15, 23, 42, 0.09);
  --radius-sm: 6px;
  --radius-md: 10px;
  --radius-lg: 14px;
  --font-sans: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, "Helvetica Neue", Arial, sans-serif;
  --font-mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", monospace;
}

:root[data-theme="dark"] {
  color-scheme: dark;
  --bg-page: #0b0f17;
  --bg-surface: #121824;
  --bg-subtle: #182030;
  --bg-hover: #1f293d;
  --bg-code: #0e1420;
  --border: #253047;
  --border-strong: #354463;
  --text-primary: #eef2ff;
  --text-secondary: #a8b3cf;
  --text-muted: #7c89a6;
  --accent: #60a5fa;
  --accent-soft: rgba(96, 165, 250, 0.14);
  --accent-border: rgba(96, 165, 250, 0.4);
  --added: #4ade80;
  --added-bg: rgba(74, 222, 128, 0.12);
  --added-border: rgba(74, 222, 128, 0.32);
  --modified: #fbbf24;
  --modified-bg: rgba(251, 191, 36, 0.12);
  --modified-border: rgba(251, 191, 36, 0.34);
  --removed: #f87171;
  --removed-bg: rgba(248, 113, 113, 0.12);
  --removed-border: rgba(248, 113, 113, 0.34);
  --error: #fca5a5;
  --error-bg: rgba(239, 68, 68, 0.18);
  --error-border: rgba(248, 113, 113, 0.45);
  --unchanged: #9ca3af;
  --unchanged-bg: rgba(156, 163, 175, 0.12);
  --unchanged-border: rgba(156, 163, 175, 0.3);
  --info: #93c5fd;
  --info-bg: rgba(96, 165, 250, 0.14);
  --info-border: rgba(96, 165, 250, 0.38);
  --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.3);
  --shadow-md: 0 18px 42px rgba(0, 0, 0, 0.45);
}

@media (prefers-color-scheme: dark) {
  :root[data-theme="system"] {
    color-scheme: dark;
    --bg-page: #0b0f17;
    --bg-surface: #121824;
    --bg-subtle: #182030;
    --bg-hover: #1f293d;
    --bg-code: #0e1420;
    --border: #253047;
    --border-strong: #354463;
    --text-primary: #eef2ff;
    --text-secondary: #a8b3cf;
    --text-muted: #7c89a6;
    --accent: #60a5fa;
    --accent-soft: rgba(96, 165, 250, 0.14);
    --accent-border: rgba(96, 165, 250, 0.4);
    --added: #4ade80;
    --added-bg: rgba(74, 222, 128, 0.12);
    --added-border: rgba(74, 222, 128, 0.32);
    --modified: #fbbf24;
    --modified-bg: rgba(251, 191, 36, 0.12);
    --modified-border: rgba(251, 191, 36, 0.34);
    --removed: #f87171;
    --removed-bg: rgba(248, 113, 113, 0.12);
    --removed-border: rgba(248, 113, 113, 0.34);
    --error: #fca5a5;
    --error-bg: rgba(239, 68, 68, 0.18);
    --error-border: rgba(248, 113, 113, 0.45);
    --unchanged: #9ca3af;
    --unchanged-bg: rgba(156, 163, 175, 0.12);
    --unchanged-border: rgba(156, 163, 175, 0.3);
    --info: #93c5fd;
    --info-bg: rgba(96, 165, 250, 0.14);
    --info-border: rgba(96, 165, 250, 0.38);
    --shadow-sm: 0 1px 2px rgba(0, 0, 0, 0.3);
    --shadow-md: 0 18px 42px rgba(0, 0, 0, 0.45);
  }
}

*, *::before, *::after {
  box-sizing: border-box;
}

html, body {
  margin: 0;
  padding: 0;
  min-height: 100%;
  background-color: var(--bg-page);
  color: var(--text-primary);
  font-family: var(--font-sans);
  font-size: 14px;
  line-height: 1.5;
  -webkit-font-smoothing: antialiased;
}

.mono {
  font-family: var(--font-mono);
}

.page-shell {
  max-width: 1240px;
  margin: 0 auto;
  padding: 24px 20px 56px;
}

.topbar {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 20px;
}

.brand-row {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.brand-badge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 3px 9px;
  border-radius: 999px;
  background-color: var(--accent-soft);
  border: 1px solid var(--accent-border);
  color: var(--accent);
  font-size: 11px;
  font-weight: 700;
  letter-spacing: 0.03em;
  text-transform: uppercase;
}

.mode-badge {
  display: inline-flex;
  align-items: center;
  padding: 3px 9px;
  border-radius: 999px;
  background-color: var(--bg-subtle);
  border: 1px solid var(--border);
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 600;
}

.enc-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 3px 9px;
  border-radius: 999px;
  background-color: var(--added-bg);
  border: 1px solid var(--added-border);
  color: var(--added);
  font-size: 11px;
  font-weight: 600;
}

.report-title {
  margin: 0;
  font-size: 22px;
  font-weight: 700;
  letter-spacing: -0.02em;
  word-break: break-word;
}

.report-subtitle {
  margin: 4px 0 0;
  font-size: 12px;
  color: var(--text-muted);
}

.topbar-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  padding: 7px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  background-color: var(--bg-surface);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease, opacity 120ms ease;
}

.btn:hover:not(:disabled) {
  background-color: var(--bg-hover);
  border-color: var(--border-strong);
}

.btn:disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.btn-primary {
  background-color: var(--accent);
  border-color: var(--accent);
  color: #ffffff;
}

.btn-primary:hover:not(:disabled) {
  filter: brightness(1.07);
  background-color: var(--accent);
  border-color: var(--accent);
}

.card {
  background-color: var(--bg-surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-sm);
  padding: 16px 18px;
  margin-bottom: 16px;
}

.card-title {
  margin: 0 0 12px;
  font-size: 13px;
  font-weight: 700;
  color: var(--text-secondary);
  text-transform: uppercase;
  letter-spacing: 0.04em;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.sides-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

.side-box {
  padding: 12px 14px;
  border-radius: var(--radius-md);
  background-color: var(--bg-subtle);
  border: 1px solid var(--border);
  min-width: 0;
}

.side-label {
  font-size: 11px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--text-muted);
  margin-bottom: 4px;
}

.side-name {
  font-size: 13px;
  font-weight: 700;
  color: var(--text-primary);
  word-break: break-all;
}

.side-meta {
  margin-top: 6px;
  display: flex;
  flex-wrap: wrap;
  gap: 6px 12px;
  font-size: 12px;
  color: var(--text-secondary);
}

.kpi-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
  gap: 10px;
  margin-bottom: 16px;
}

.kpi-card {
  background-color: var(--bg-surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 12px 14px;
  text-align: left;
  font-family: inherit;
  color: inherit;
  display: flex;
  flex-direction: column;
  gap: 4px;
  box-shadow: var(--shadow-sm);
}

button.kpi-card {
  cursor: pointer;
  transition: transform 120ms ease, border-color 120ms ease, background-color 120ms ease;
}

button.kpi-card:hover {
  transform: translateY(-1px);
  border-color: var(--border-strong);
}

.kpi-card.is-active {
  box-shadow: 0 0 0 2px var(--accent-border);
}

.kpi-label {
  font-size: 11px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  color: var(--text-muted);
}

.kpi-value {
  font-size: 22px;
  font-weight: 700;
  line-height: 1.15;
}

.kpi-card.tone-added .kpi-value { color: var(--added); }
.kpi-card.tone-modified .kpi-value { color: var(--modified); }
.kpi-card.tone-removed .kpi-value { color: var(--removed); }
.kpi-card.tone-error .kpi-value { color: var(--error); }
.kpi-card.tone-unchanged .kpi-value { color: var(--unchanged); }

.storage-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
  gap: 10px;
}

.storage-item {
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  background-color: var(--bg-subtle);
  border: 1px solid var(--border);
}

.storage-label {
  font-size: 11px;
  color: var(--text-muted);
  margin-bottom: 2px;
}

.storage-val {
  font-size: 14px;
  font-weight: 700;
}

.storage-val.is-pos { color: var(--added); }
.storage-val.is-neg { color: var(--removed); }

.storage-bar {
  margin-top: 12px;
  height: 8px;
  border-radius: 999px;
  background-color: var(--bg-subtle);
  border: 1px solid var(--border);
  overflow: hidden;
  display: flex;
}

.storage-bar-added { background-color: var(--added); height: 100%; }
.storage-bar-modified { background-color: var(--modified); height: 100%; }
.storage-bar-removed { background-color: var(--removed); height: 100%; }

.notice-banner {
  padding: 10px 14px;
  border-radius: var(--radius-md);
  border: 1px solid var(--info-border);
  background-color: var(--info-bg);
  color: var(--info);
  font-size: 12.5px;
  margin-bottom: 14px;
}

.notice-banner.is-warning {
  border-color: var(--modified-border);
  background-color: var(--modified-bg);
  color: var(--modified);
}

.notice-banner.is-success {
  border-color: var(--added-border);
  background-color: var(--added-bg);
  color: var(--added);
}

.warning-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.warning-item {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 9px 12px;
  border-radius: var(--radius-sm);
  background-color: var(--bg-subtle);
  border: 1px solid var(--border);
  font-size: 12.5px;
}

.sev-pill {
  flex-shrink: 0;
  padding: 2px 7px;
  border-radius: 999px;
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.04em;
  text-transform: uppercase;
}

.sev-critical { background: var(--error-bg); color: var(--error); border: 1px solid var(--error-border); }
.sev-warning { background: var(--modified-bg); color: var(--modified); border: 1px solid var(--modified-border); }
.sev-info { background: var(--info-bg); color: var(--info); border: 1px solid var(--info-border); }

.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 12px;
}

.search-wrap {
  position: relative;
  flex: 1 1 260px;
  max-width: 440px;
}

.search-input {
  width: 100%;
  padding: 8px 34px 8px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  background-color: var(--bg-subtle);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 13px;
}

.search-input:focus {
  outline: none;
  border-color: var(--accent);
  background-color: var(--bg-surface);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.search-clear {
  position: absolute;
  right: 6px;
  top: 50%;
  transform: translateY(-50%);
  border: none;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  font-size: 14px;
  padding: 2px 6px;
  border-radius: 4px;
}

.search-clear:hover {
  color: var(--text-primary);
  background-color: var(--bg-hover);
}

.filter-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.chip {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 5px 10px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background-color: var(--bg-subtle);
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 11.5px;
  font-weight: 600;
  cursor: pointer;
  opacity: 0.72;
  transition: opacity 120ms ease, background-color 120ms ease, border-color 120ms ease;
}

.chip:hover { opacity: 0.95; }
.chip.is-active { opacity: 1; }
.chip.tone-added.is-active { background: var(--added-bg); border-color: var(--added-border); color: var(--added); }
.chip.tone-modified.is-active { background: var(--modified-bg); border-color: var(--modified-border); color: var(--modified); }
.chip.tone-removed.is-active { background: var(--removed-bg); border-color: var(--removed-border); color: var(--removed); }
.chip.tone-error.is-active { background: var(--error-bg); border-color: var(--error-border); color: var(--error); }
.chip.tone-unchanged.is-active { background: var(--unchanged-bg); border-color: var(--unchanged-border); color: var(--unchanged); }

.toolbar-right {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}

.seg-group {
  display: inline-flex;
  padding: 2px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border);
  background-color: var(--bg-subtle);
}

.seg-item {
  border: none;
  background: transparent;
  color: var(--text-secondary);
  font-family: inherit;
  font-size: 11.5px;
  font-weight: 600;
  padding: 4px 9px;
  border-radius: 4px;
  cursor: pointer;
}

.seg-item.is-active {
  background-color: var(--bg-surface);
  color: var(--text-primary);
  box-shadow: var(--shadow-sm);
}

.table-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 12px;
  color: var(--text-muted);
  margin-bottom: 10px;
}

.table-scroll {
  overflow-x: auto;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
}

table.report-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 12.5px;
}

table.report-table th {
  text-align: left;
  padding: 9px 11px;
  background-color: var(--bg-subtle);
  color: var(--text-secondary);
  font-size: 11px;
  font-weight: 700;
  text-transform: uppercase;
  letter-spacing: 0.03em;
  border-bottom: 1px solid var(--border);
  white-space: nowrap;
}

table.report-table td {
  padding: 8px 11px;
  border-bottom: 1px solid var(--border);
  vertical-align: top;
}

table.report-table tbody tr:last-child td {
  border-bottom: none;
}

table.report-table tbody tr:hover {
  background-color: var(--bg-hover);
}

.status-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 700;
  white-space: nowrap;
}

.status-added { background: var(--added-bg); color: var(--added); border: 1px solid var(--added-border); }
.status-modified { background: var(--modified-bg); color: var(--modified); border: 1px solid var(--modified-border); }
.status-removed { background: var(--removed-bg); color: var(--removed); border: 1px solid var(--removed-border); }
.status-error { background: var(--error-bg); color: var(--error); border: 1px solid var(--error-border); }
.status-unchanged { background: var(--unchanged-bg); color: var(--unchanged); border: 1px solid var(--unchanged-border); }

.path-cell {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  min-width: 220px;
  word-break: break-all;
}

.path-text {
  font-weight: 500;
  color: var(--text-primary);
}

.sub-detail {
  display: block;
  margin-top: 2px;
  font-size: 11px;
  color: var(--text-muted);
}

.hash-pill {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px 6px;
  border-radius: 4px;
  background-color: var(--bg-code);
  border: 1px solid var(--border);
  font-size: 11px;
  color: var(--text-secondary);
  word-break: break-all;
}

.copy-mini {
  border: 1px solid transparent;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  padding: 1px 5px;
  border-radius: 4px;
  font-size: 11px;
  line-height: 1.3;
  flex-shrink: 0;
}

.copy-mini:hover {
  background-color: var(--bg-subtle);
  border-color: var(--border);
  color: var(--text-primary);
}

.copy-mini.is-copied {
  color: var(--added);
}

.folder-group {
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  margin-bottom: 10px;
  overflow: hidden;
  background-color: var(--bg-surface);
}

.folder-summary {
  list-style: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 9px 13px;
  background-color: var(--bg-subtle);
  cursor: pointer;
  font-size: 12.5px;
  font-weight: 700;
  user-select: none;
}

.folder-summary::-webkit-details-marker { display: none; }

.folder-count {
  font-size: 11px;
  font-weight: 600;
  color: var(--text-muted);
  padding: 1px 7px;
  border-radius: 999px;
  background-color: var(--bg-surface);
  border: 1px solid var(--border);
}

.folder-group .table-scroll {
  border: none;
  border-top: 1px solid var(--border);
  border-radius: 0;
}

.load-more-row {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  margin-top: 14px;
}

.empty-box {
  padding: 28px 16px;
  text-align: center;
  color: var(--text-muted);
  font-size: 13px;
  border: 1px dashed var(--border);
  border-radius: var(--radius-md);
}

.report-footer {
  margin-top: 26px;
  padding-top: 14px;
  border-top: 1px solid var(--border);
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11.5px;
  color: var(--text-muted);
}

/* Lock screen */
.lock-shell {
  min-height: 100vh;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
}

.lock-card {
  width: 100%;
  max-width: 440px;
  background-color: var(--bg-surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-md);
  padding: 28px 26px;
}

.lock-icon-wrap {
  width: 48px;
  height: 48px;
  border-radius: 12px;
  background-color: var(--accent-soft);
  border: 1px solid var(--accent-border);
  color: var(--accent);
  display: flex;
  align-items: center;
  justify-content: center;
  margin-bottom: 14px;
}

.lock-title {
  margin: 0 0 6px;
  font-size: 19px;
  font-weight: 700;
}

.lock-desc {
  margin: 0 0 18px;
  font-size: 13px;
  color: var(--text-secondary);
}

.lock-hint {
  margin: 0 0 16px;
  padding: 9px 12px;
  border-radius: var(--radius-sm);
  background-color: var(--bg-subtle);
  border: 1px solid var(--border);
  font-size: 12px;
  color: var(--text-secondary);
}

.pw-field-wrap {
  position: relative;
  margin-bottom: 12px;
}

.pw-input {
  width: 100%;
  padding: 10px 42px 10px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background-color: var(--bg-subtle);
  color: var(--text-primary);
  font-family: inherit;
  font-size: 14px;
}

.pw-input:focus {
  outline: none;
  border-color: var(--accent);
  background-color: var(--bg-surface);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.pw-toggle {
  position: absolute;
  right: 8px;
  top: 50%;
  transform: translateY(-50%);
  border: none;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  padding: 4px 6px;
  border-radius: 4px;
  font-size: 12px;
  font-weight: 600;
}

.pw-toggle:hover {
  color: var(--text-primary);
  background-color: var(--bg-hover);
}

.lock-error {
  margin: 0 0 12px;
  padding: 9px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--error-border);
  background-color: var(--error-bg);
  color: var(--error);
  font-size: 12.5px;
}

.lock-submit {
  width: 100%;
  padding: 10px 14px;
  font-size: 13.5px;
}

.lock-foot {
  margin-top: 16px;
  padding-top: 12px;
  border-top: 1px solid var(--border);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  color: var(--text-muted);
}

.hidden { display: none !important; }

@media (max-width: 760px) {
  .sides-grid { grid-template-columns: 1fr; }
  .page-shell { padding: 16px 12px 40px; }
}

@media print {
  .topbar-actions, .toolbar, .load-more-row, .copy-mini { display: none !important; }
  body { background: #ffffff; color: #111827; }
  .card, .kpi-card, .folder-group { box-shadow: none; break-inside: avoid; }
}
"#;

/// Self-contained pure-JS RFC 2898 PBKDF2-HMAC-SHA256 + NIST SP 800-38D AES-256-GCM fallback.
///
/// Embedded ONLY in password-protected reports and invoked ONLY when `window.crypto.subtle` is
/// unavailable (for example, non-HTTPS intranet hosting or restricted `file://` contexts).
pub const HTML_REPORT_CRYPTO_FALLBACK_JS: &str = r#"(function () {
  const K_SHA = new Uint32Array([
    0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
    0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
    0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
    0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
    0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
    0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
    0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
    0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2
  ]);
  const H_INIT = new Uint32Array([
    0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19
  ]);
  const W_BUF = new Uint32Array(64);

  function sha256Compress(state, block, offset) {
    for (let i = 0; i < 16; i++) {
      const o = offset + i * 4;
      W_BUF[i] = ((block[o] << 24) | (block[o + 1] << 16) | (block[o + 2] << 8) | block[o + 3]) >>> 0;
    }
    for (let i = 16; i < 64; i++) {
      const w15 = W_BUF[i - 15], w2 = W_BUF[i - 2];
      const s0 = ((w15 >>> 7) | (w15 << 25)) ^ ((w15 >>> 18) | (w15 << 14)) ^ (w15 >>> 3);
      const s1 = ((w2 >>> 17) | (w2 << 15)) ^ ((w2 >>> 19) | (w2 << 13)) ^ (w2 >>> 10);
      W_BUF[i] = (W_BUF[i - 16] + s0 + W_BUF[i - 7] + s1) >>> 0;
    }
    let a = state[0], b = state[1], c = state[2], d = state[3];
    let e = state[4], f = state[5], g = state[6], h = state[7];
    for (let i = 0; i < 64; i++) {
      const S1 = ((e >>> 6) | (e << 26)) ^ ((e >>> 11) | (e << 21)) ^ ((e >>> 25) | (e << 7));
      const ch = (e & f) ^ (~e & g);
      const t1 = (h + S1 + ch + K_SHA[i] + W_BUF[i]) >>> 0;
      const S0 = ((a >>> 2) | (a << 30)) ^ ((a >>> 13) | (a << 19)) ^ ((a >>> 22) | (a << 10));
      const maj = (a & b) ^ (a & c) ^ (b & c);
      const t2 = (S0 + maj) >>> 0;
      h = g; g = f; f = e; e = (d + t1) >>> 0;
      d = c; c = b; b = a; a = (t1 + t2) >>> 0;
    }
    state[0] = (state[0] + a) >>> 0; state[1] = (state[1] + b) >>> 0;
    state[2] = (state[2] + c) >>> 0; state[3] = (state[3] + d) >>> 0;
    state[4] = (state[4] + e) >>> 0; state[5] = (state[5] + f) >>> 0;
    state[6] = (state[6] + g) >>> 0; state[7] = (state[7] + h) >>> 0;
  }

  function sha256(msg, initState, prefixBytes) {
    const state = initState ? new Uint32Array(initState) : new Uint32Array(H_INIT);
    const totalLen = (prefixBytes || 0) + msg.length;
    const rem = msg.length & 63;
    const fullEnd = msg.length - rem;
    for (let o = 0; o < fullEnd; o += 64) sha256Compress(state, msg, o);
    const padLen = rem < 56 ? 64 : 128;
    const tail = new Uint8Array(padLen);
    tail.set(msg.subarray(fullEnd), 0);
    tail[rem] = 0x80;
    const bitLenHi = Math.floor(totalLen / 0x20000000);
    const bitLenLo = (totalLen << 3) >>> 0;
    tail[padLen - 8] = (bitLenHi >>> 24) & 255;
    tail[padLen - 7] = (bitLenHi >>> 16) & 255;
    tail[padLen - 6] = (bitLenHi >>> 8) & 255;
    tail[padLen - 5] = bitLenHi & 255;
    tail[padLen - 4] = (bitLenLo >>> 24) & 255;
    tail[padLen - 3] = (bitLenLo >>> 16) & 255;
    tail[padLen - 2] = (bitLenLo >>> 8) & 255;
    tail[padLen - 1] = bitLenLo & 255;
    sha256Compress(state, tail, 0);
    if (padLen === 128) sha256Compress(state, tail, 64);
    const out = new Uint8Array(32);
    for (let i = 0; i < 8; i++) {
      out[i * 4] = (state[i] >>> 24) & 255;
      out[i * 4 + 1] = (state[i] >>> 16) & 255;
      out[i * 4 + 2] = (state[i] >>> 8) & 255;
      out[i * 4 + 3] = state[i] & 255;
    }
    return out;
  }

  async function pbkdf2Sha256(passwordBytes, saltBytes, iterations) {
    const keyBlock = new Uint8Array(64);
    if (passwordBytes.length > 64) {
      keyBlock.set(sha256(passwordBytes));
    } else {
      keyBlock.set(passwordBytes);
    }
    const ipad = new Uint8Array(64);
    const opad = new Uint8Array(64);
    for (let i = 0; i < 64; i++) {
      ipad[i] = keyBlock[i] ^ 0x36;
      opad[i] = keyBlock[i] ^ 0x5c;
    }
    const innerBase = new Uint32Array(H_INIT);
    sha256Compress(innerBase, ipad, 0);
    const outerBase = new Uint32Array(H_INIT);
    sha256Compress(outerBase, opad, 0);

    const firstInput = new Uint8Array(saltBytes.length + 4);
    firstInput.set(saltBytes, 0);
    firstInput[saltBytes.length + 3] = 1;
    const u = sha256(sha256(firstInput, innerBase, 64), outerBase, 64);
    const dk = new Uint8Array(u);

    // Zero-allocation scratch buffers for the PBKDF2-HMAC-SHA256 hot loop:
    // every inner/outer pass hashes 64 (key block) + 32 (digest) = 96 bytes = 768 bits (0x0300).
    const st = new Uint32Array(8);
    const blk = new Uint8Array(64);
    blk[32] = 0x80;
    blk[62] = 0x03;
    blk[63] = 0x00;

    const CHUNK = 15000;
    for (let i = 1; i < iterations; i++) {
      blk.set(u, 0);
      st.set(innerBase);
      sha256Compress(st, blk, 0);
      for (let j = 0; j < 8; j++) {
        const w = st[j];
        blk[j * 4] = (w >>> 24) & 255;
        blk[j * 4 + 1] = (w >>> 16) & 255;
        blk[j * 4 + 2] = (w >>> 8) & 255;
        blk[j * 4 + 3] = w & 255;
      }
      st.set(outerBase);
      sha256Compress(st, blk, 0);
      for (let j = 0; j < 8; j++) {
        const w = st[j];
        const b0 = (w >>> 24) & 255;
        const b1 = (w >>> 16) & 255;
        const b2 = (w >>> 8) & 255;
        const b3 = w & 255;
        const off = j * 4;
        u[off] = b0; dk[off] ^= b0;
        u[off + 1] = b1; dk[off + 1] ^= b1;
        u[off + 2] = b2; dk[off + 2] ^= b2;
        u[off + 3] = b3; dk[off + 3] ^= b3;
      }
      if ((i % CHUNK) === 0) {
        await new Promise((r) => setTimeout(r, 0));
      }
    }
    return dk;
  }

  // AES-256 (FIPS 197)
  const SBOX = new Uint8Array([
    0x63,0x7c,0x77,0x7b,0xf2,0x6b,0x6f,0xc5,0x30,0x01,0x67,0x2b,0xfe,0xd7,0xab,0x76,
    0xca,0x82,0xc9,0x7d,0xfa,0x59,0x47,0xf0,0xad,0xd4,0xa2,0xaf,0x9c,0xa4,0x72,0xc0,
    0xb7,0xfd,0x93,0x26,0x36,0x3f,0xf7,0xcc,0x34,0xa5,0xe5,0xf1,0x71,0xd8,0x31,0x15,
    0x04,0xc7,0x23,0xc3,0x18,0x96,0x05,0x9a,0x07,0x12,0x80,0xe2,0xeb,0x27,0xb2,0x75,
    0x09,0x83,0x2c,0x1a,0x1b,0x6e,0x5a,0xa0,0x52,0x3b,0xd6,0xb3,0x29,0xe3,0x2f,0x84,
    0x53,0xd1,0x00,0xed,0x20,0xfc,0xb1,0x5b,0x6a,0xcb,0xbe,0x39,0x4a,0x4c,0x58,0xcf,
    0xd0,0xef,0xaa,0xfb,0x43,0x4d,0x33,0x85,0x45,0xf9,0x02,0x7f,0x50,0x3c,0x9f,0xa8,
    0x51,0xa3,0x40,0x8f,0x92,0x9d,0x38,0xf5,0xbc,0xb6,0xda,0x21,0x10,0xff,0xf3,0xd2,
    0xcd,0x0c,0x13,0xec,0x5f,0x97,0x44,0x17,0xc4,0xa7,0x7e,0x3d,0x64,0x5d,0x19,0x73,
    0x60,0x81,0x4f,0xdc,0x22,0x2a,0x90,0x88,0x46,0xee,0xb8,0x14,0xde,0x5e,0x0b,0xdb,
    0xe0,0x32,0x3a,0x0a,0x49,0x06,0x24,0x5c,0xc2,0xd3,0xac,0x62,0x91,0x95,0xe4,0x79,
    0xe7,0xc8,0x37,0x6d,0x8d,0xd5,0x4e,0xa9,0x6c,0x56,0xf4,0xea,0x65,0x7a,0xae,0x08,
    0xba,0x78,0x25,0x2e,0x1c,0xa6,0xb4,0xc6,0xe8,0xdd,0x74,0x1f,0x4b,0xbd,0x8b,0x8a,
    0x70,0x3e,0xb5,0x66,0x48,0x03,0xf6,0x0e,0x61,0x35,0x57,0xb9,0x86,0xc1,0x1d,0x9e,
    0xe1,0xf8,0x98,0x11,0x69,0xd9,0x8e,0x94,0x9b,0x1e,0x87,0xe9,0xce,0x55,0x28,0xdf,
    0x8c,0xa1,0x89,0x0d,0xbf,0xe6,0x42,0x68,0x41,0x99,0x2d,0x0f,0xb0,0x54,0xbb,0x16
  ]);
  const RCON = new Uint8Array([0x01,0x02,0x04,0x08,0x10,0x20,0x40]);

  function xtime(a) { return ((a << 1) ^ ((a & 0x80) ? 0x1b : 0)) & 0xff; }

  function aes256ExpandKey(key) {
    const rk = new Uint8Array(240);
    rk.set(key, 0);
    let rconIdx = 0;
    const tmp = new Uint8Array(4);
    for (let i = 32; i < 240; i += 4) {
      tmp[0] = rk[i - 4]; tmp[1] = rk[i - 3]; tmp[2] = rk[i - 2]; tmp[3] = rk[i - 1];
      if ((i & 31) === 0) {
        const t = tmp[0];
        tmp[0] = SBOX[tmp[1]] ^ RCON[rconIdx++];
        tmp[1] = SBOX[tmp[2]];
        tmp[2] = SBOX[tmp[3]];
        tmp[3] = SBOX[t];
      } else if ((i & 31) === 16) {
        tmp[0] = SBOX[tmp[0]]; tmp[1] = SBOX[tmp[1]];
        tmp[2] = SBOX[tmp[2]]; tmp[3] = SBOX[tmp[3]];
      }
      rk[i]     = rk[i - 32] ^ tmp[0];
      rk[i + 1] = rk[i - 31] ^ tmp[1];
      rk[i + 2] = rk[i - 30] ^ tmp[2];
      rk[i + 3] = rk[i - 29] ^ tmp[3];
    }
    return rk;
  }

  function aes256EncryptBlock(rk, inp) {
    const s = new Uint8Array(16);
    for (let i = 0; i < 16; i++) s[i] = inp[i] ^ rk[i];
    for (let r = 1; r <= 14; r++) {
      for (let i = 0; i < 16; i++) s[i] = SBOX[s[i]];
      let t = s[1]; s[1] = s[5]; s[5] = s[9]; s[9] = s[13]; s[13] = t;
      t = s[2]; s[2] = s[10]; s[10] = t; t = s[6]; s[6] = s[14]; s[14] = t;
      t = s[15]; s[15] = s[11]; s[11] = s[7]; s[7] = s[3]; s[3] = t;
      if (r < 14) {
        for (let c = 0; c < 16; c += 4) {
          const a0 = s[c], a1 = s[c + 1], a2 = s[c + 2], a3 = s[c + 3];
          const u = a0 ^ a1 ^ a2 ^ a3;
          s[c]     ^= u ^ xtime(a0 ^ a1);
          s[c + 1] ^= u ^ xtime(a1 ^ a2);
          s[c + 2] ^= u ^ xtime(a2 ^ a3);
          s[c + 3] ^= u ^ xtime(a3 ^ a0);
        }
      }
      const ro = r * 16;
      for (let i = 0; i < 16; i++) s[i] ^= rk[ro + i];
    }
    return s;
  }

  // 4-bit Shoup table GF(2^128) multiplication for GHASH (NIST SP 800-38D)
  const GHASH_R4 = new Uint32Array([
    0x00000000, 0x1c200000, 0x38400000, 0x24600000,
    0x70800000, 0x6ca00000, 0x48c00000, 0x54e00000,
    0xe1000000, 0xfd200000, 0xd9400000, 0xc5600000,
    0x91800000, 0x8da00000, 0xa9c00000, 0xb5e00000
  ]);

  function buildGhashTable(h) {
    const tbl = new Uint32Array(64);
    // tbl[8] = H (MSB-first polynomial basis)
    tbl[32] = ((h[0] << 24) | (h[1] << 16) | (h[2] << 8) | h[3]) >>> 0;
    tbl[33] = ((h[4] << 24) | (h[5] << 16) | (h[6] << 8) | h[7]) >>> 0;
    tbl[34] = ((h[8] << 24) | (h[9] << 16) | (h[10] << 8) | h[11]) >>> 0;
    tbl[35] = ((h[12] << 24) | (h[13] << 16) | (h[14] << 8) | h[15]) >>> 0;
    for (let bit = 4; bit >= 1; bit >>= 1) {
      const prev = (bit << 1) << 2;
      const cur = bit << 2;
      const p0 = tbl[prev], p1 = tbl[prev + 1], p2 = tbl[prev + 2], p3 = tbl[prev + 3];
      const lsb = p3 & 1;
      tbl[cur + 3] = ((p3 >>> 1) | (p2 << 31)) >>> 0;
      tbl[cur + 2] = ((p2 >>> 1) | (p1 << 31)) >>> 0;
      tbl[cur + 1] = ((p1 >>> 1) | (p0 << 31)) >>> 0;
      tbl[cur] = ((p0 >>> 1) ^ (lsb ? 0xe1000000 : 0)) >>> 0;
    }
    for (let i = 2; i < 16; i <<= 1) {
      const io = i << 2;
      for (let j = 1; j < i; j++) {
        const jo = j << 2;
        const dst = (i + j) << 2;
        tbl[dst]     = (tbl[io]     ^ tbl[jo]) >>> 0;
        tbl[dst + 1] = (tbl[io + 1] ^ tbl[jo + 1]) >>> 0;
        tbl[dst + 2] = (tbl[io + 2] ^ tbl[jo + 2]) >>> 0;
        tbl[dst + 3] = (tbl[io + 3] ^ tbl[jo + 3]) >>> 0;
      }
    }
    return tbl;
  }

  function ghash(h, aad, ct) {
    const tbl = buildGhashTable(h);
    const y = new Uint8Array(16);
    const mulInPlace = () => {
      let z0 = 0, z1 = 0, z2 = 0, z3 = 0;
      for (let i = 15; i >= 0; i--) {
        const b = y[i];
        let rem = z3 & 0x0f;
        z3 = ((z3 >>> 4) | (z2 << 28)) >>> 0;
        z2 = ((z2 >>> 4) | (z1 << 28)) >>> 0;
        z1 = ((z1 >>> 4) | (z0 << 28)) >>> 0;
        z0 = ((z0 >>> 4) ^ GHASH_R4[rem]) >>> 0;
        let ti = (b & 0x0f) << 2;
        z0 = (z0 ^ tbl[ti]) >>> 0;
        z1 = (z1 ^ tbl[ti + 1]) >>> 0;
        z2 = (z2 ^ tbl[ti + 2]) >>> 0;
        z3 = (z3 ^ tbl[ti + 3]) >>> 0;

        rem = z3 & 0x0f;
        z3 = ((z3 >>> 4) | (z2 << 28)) >>> 0;
        z2 = ((z2 >>> 4) | (z1 << 28)) >>> 0;
        z1 = ((z1 >>> 4) | (z0 << 28)) >>> 0;
        z0 = ((z0 >>> 4) ^ GHASH_R4[rem]) >>> 0;
        ti = (b >>> 4) << 2;
        z0 = (z0 ^ tbl[ti]) >>> 0;
        z1 = (z1 ^ tbl[ti + 1]) >>> 0;
        z2 = (z2 ^ tbl[ti + 2]) >>> 0;
        z3 = (z3 ^ tbl[ti + 3]) >>> 0;
      }
      y[0] = (z0 >>> 24) & 255; y[1] = (z0 >>> 16) & 255; y[2] = (z0 >>> 8) & 255; y[3] = z0 & 255;
      y[4] = (z1 >>> 24) & 255; y[5] = (z1 >>> 16) & 255; y[6] = (z1 >>> 8) & 255; y[7] = z1 & 255;
      y[8] = (z2 >>> 24) & 255; y[9] = (z2 >>> 16) & 255; y[10] = (z2 >>> 8) & 255; y[11] = z2 & 255;
      y[12] = (z3 >>> 24) & 255; y[13] = (z3 >>> 16) & 255; y[14] = (z3 >>> 8) & 255; y[15] = z3 & 255;
    };
    const feed = (buf) => {
      for (let o = 0; o < buf.length; o += 16) {
        const end = Math.min(16, buf.length - o);
        for (let i = 0; i < end; i++) y[i] ^= buf[o + i];
        mulInPlace();
      }
    };
    feed(aad);
    feed(ct);
    const lenBlock = new Uint8Array(16);
    const aadBitsHi = Math.floor((aad.length * 8) / 0x100000000);
    const aadBitsLo = (aad.length * 8) >>> 0;
    const ctBitsHi = Math.floor((ct.length * 8) / 0x100000000);
    const ctBitsLo = (ct.length * 8) >>> 0;
    lenBlock[0] = (aadBitsHi >>> 24) & 255; lenBlock[1] = (aadBitsHi >>> 16) & 255;
    lenBlock[2] = (aadBitsHi >>> 8) & 255;  lenBlock[3] = aadBitsHi & 255;
    lenBlock[4] = (aadBitsLo >>> 24) & 255; lenBlock[5] = (aadBitsLo >>> 16) & 255;
    lenBlock[6] = (aadBitsLo >>> 8) & 255;  lenBlock[7] = aadBitsLo & 255;
    lenBlock[8] = (ctBitsHi >>> 24) & 255;  lenBlock[9] = (ctBitsHi >>> 16) & 255;
    lenBlock[10] = (ctBitsHi >>> 8) & 255;  lenBlock[11] = ctBitsHi & 255;
    lenBlock[12] = (ctBitsLo >>> 24) & 255; lenBlock[13] = (ctBitsLo >>> 16) & 255;
    lenBlock[14] = (ctBitsLo >>> 8) & 255;  lenBlock[15] = ctBitsLo & 255;
    for (let i = 0; i < 16; i++) y[i] ^= lenBlock[i];
    mulInPlace();
    return y;
  }

  function inc32(ctr) {
    let v = ((ctr[12] << 24) | (ctr[13] << 16) | (ctr[14] << 8) | ctr[15]) >>> 0;
    v = (v + 1) >>> 0;
    ctr[12] = (v >>> 24) & 255; ctr[13] = (v >>> 16) & 255;
    ctr[14] = (v >>> 8) & 255;  ctr[15] = v & 255;
  }

  function aes256GcmDecrypt(key, iv, aad, ctWithTag) {
    if (iv.length !== 12 || ctWithTag.length < 16) {
      throw new Error("Invalid AES-GCM parameters");
    }
    const ct = ctWithTag.subarray(0, ctWithTag.length - 16);
    const tag = ctWithTag.subarray(ctWithTag.length - 16);
    const rk = aes256ExpandKey(key);
    const h = aes256EncryptBlock(rk, new Uint8Array(16));
    const j0 = new Uint8Array(16);
    j0.set(iv, 0);
    j0[15] = 1;
    const tagMask = aes256EncryptBlock(rk, j0);
    const expectedTag = ghash(h, aad, ct);
    let diff = 0;
    for (let i = 0; i < 16; i++) diff |= (expectedTag[i] ^ tagMask[i]) ^ tag[i];
    if (diff !== 0) {
      throw new Error("AES-GCM authentication failed");
    }
    const plain = new Uint8Array(ct.length);
    const ctr = new Uint8Array(j0);
    for (let o = 0; o < ct.length; o += 16) {
      inc32(ctr);
      const ks = aes256EncryptBlock(rk, ctr);
      const end = Math.min(16, ct.length - o);
      for (let i = 0; i < end; i++) plain[o + i] = ct[o + i] ^ ks[i];
    }
    return plain;
  }

  globalThis.__BH_CRYPTO_FALLBACK__ = {
    async decryptEnvelope(passwordBytes, saltBytes, ivBytes, aadBytes, ctBytes, iterations) {
      const key = await pbkdf2Sha256(passwordBytes, saltBytes, iterations);
      return aes256GcmDecrypt(key, ivBytes, aadBytes, ctBytes);
    }
  };
})();
"#;

/// Main client-side interactive renderer and decryption controller for standalone HTML reports.
pub const HTML_REPORT_APP_JS: &str = r#"(function () {
  "use strict";

  const I18N = {
    en: {
      brand: "BulkHash Report",
      encryptedBadge: "AES-256-GCM Encrypted",
      modeSnapshot: "Snapshot vs. Snapshot",
      modeLive: "Snapshot vs. Live Folder",
      generatedAt: "Generated",
      themeLight: "Light",
      themeDark: "Dark",
      print: "Print",
      lock: "Lock report",
      beforeSide: "Before (Baseline)",
      afterSide: "After (Target)",
      metaAlgo: "Algorithm",
      metaOs: "OS",
      metaDate: "Date",
      kpiAdded: "Added",
      kpiModified: "Modified",
      kpiRemoved: "Removed",
      kpiError: "Errors",
      kpiUnchanged: "Unchanged",
      kpiTotalChanges: "Total Changes",
      kpiTotalFiles: "Total Files",
      kpiAffectedDirs: "Affected Folders",
      storageHeading: "Storage Impact",
      storageBefore: "Before (Total)",
      storageAfter: "After (Total)",
      storageNetDelta: "Net Delta",
      storageAdded: "Added Files",
      storageRemoved: "Removed Files",
      storageModifiedDelta: "Modified Net Delta",
      storageUnknownNote: "Some files are missing size metadata; totals only include known sizes.",
      warningsHeading: "Comparison Warnings",
      sevCritical: "Critical",
      sevWarning: "Warning",
      sevInfo: "Info",
      truncatedDiffNotice: "Comparison depth was truncated (max_depth reached); results may be incomplete.",
      activeFilterPrefix: "Export filter applied:",
      previewTruncatedNotice: "Preview truncated ({omitted} additional entries will be included in the full export).",
      filesHeading: "File Changes",
      searchPlaceholder: "Search path, filename, or hash…",
      viewFlat: "Flat List",
      viewGrouped: "By Folder",
      hashesShort: "Short Hashes",
      hashesFull: "Full Hashes",
      colStatus: "Status",
      colFile: "File",
      colDetail: "Details",
      colSize: "Size",
      colModifiedUtc: "Modified (UTC)",
      colHash: "Hash",
      showingCount: "Showing {shown} of {total} entries",
      loadMore: "Load {count} more",
      showAll: "Show all ({count})",
      identicalNotice: "No differences detected — both sides are identical.",
      emptyFilterNotice: "No entries match the current search or status filter.",
      copy: "Copy",
      copied: "Copied",
      rootFolder: "(Root Directory)",
      footerGenerated: "Generated by BulkHash",
      lockTitle: "Password-Protected Diff Report",
      lockDesc: "This BulkHash report is encrypted end-to-end with AES-256-GCM. Enter the password to decrypt and view it locally in your browser.",
      lockHintPrefix: "Hint:",
      lockPasswordPlaceholder: "Enter report password…",
      lockShow: "Show",
      lockHide: "Hide",
      lockUnlock: "Unlock Report",
      lockUnlocking: "Decrypting…",
      lockEmptyErr: "Please enter a password.",
      lockWrongErr: "Incorrect password or corrupted report data.",
      lockFooterCrypto: "AES-256-GCM · PBKDF2-HMAC-SHA256 · Offline client-side decryption",
      statusAdded: "+ Added",
      statusModified: "~ Modified",
      statusRemoved: "− Removed",
      statusError: "! Error",
      statusUnchanged: "= Unchanged"
    },
    de: {
      brand: "BulkHash Bericht",
      encryptedBadge: "AES-256-GCM verschlüsselt",
      modeSnapshot: "Snapshot vs. Snapshot",
      modeLive: "Snapshot vs. Live-Ordner",
      generatedAt: "Erstellt am",
      themeLight: "Hell",
      themeDark: "Dunkel",
      print: "Drucken",
      lock: "Sperren",
      beforeSide: "Vorher (Basis)",
      afterSide: "Nachher (Ziel)",
      metaAlgo: "Algorithmus",
      metaOs: "OS",
      metaDate: "Datum",
      kpiAdded: "Hinzugefügt",
      kpiModified: "Geändert",
      kpiRemoved: "Gelöscht",
      kpiError: "Fehler",
      kpiUnchanged: "Unverändert",
      kpiTotalChanges: "Änderungen gesamt",
      kpiTotalFiles: "Dateien gesamt",
      kpiAffectedDirs: "Betroffene Ordner",
      storageHeading: "Speicherplatz-Auswirkung",
      storageBefore: "Vorher (Gesamt)",
      storageAfter: "Nachher (Gesamt)",
      storageNetDelta: "Netto-Differenz",
      storageAdded: "Neue Dateien",
      storageRemoved: "Gelöschte Dateien",
      storageModifiedDelta: "Geänderte Dateien (Netto)",
      storageUnknownNote: "Für einzelne Dateien fehlen Größenangaben; Summen enthalten nur bekannte Dateigrößen.",
      warningsHeading: "Vergleichshinweise",
      sevCritical: "Kritisch",
      sevWarning: "Warnung",
      sevInfo: "Info",
      truncatedDiffNotice: "Die Vergleichstiefe wurde begrenzt (max_depth erreicht); Ergebnisse können unvollständig sein.",
      activeFilterPrefix: "Exportfilter aktiv:",
      previewTruncatedNotice: "Vorschau gekürzt ({omitted} weitere Einträge beim vollständigen Export enthalten).",
      filesHeading: "Dateiänderungen",
      searchPlaceholder: "Pfad, Dateiname oder Hash durchsuchen…",
      viewFlat: "Flache Liste",
      viewGrouped: "Nach Ordnern",
      hashesShort: "Kurze Hashes",
      hashesFull: "Vollständige Hashes",
      colStatus: "Status",
      colFile: "Datei",
      colDetail: "Details",
      colSize: "Größe",
      colModifiedUtc: "Geändert (UTC)",
      colHash: "Hash",
      showingCount: "{shown} von {total} Einträgen angezeigt",
      loadMore: "{count} weitere laden",
      showAll: "Alle anzeigen ({count})",
      identicalNotice: "Keine Unterschiede gefunden — beide Seiten sind identisch.",
      emptyFilterNotice: "Keine Einträge entsprechen dem aktuellen Such- oder Statusfilter.",
      copy: "Kopieren",
      copied: "Kopiert",
      rootFolder: "(Wurzelverzeichnis)",
      footerGenerated: "Erstellt mit BulkHash",
      lockTitle: "Passwortgeschützter Diff-Bericht",
      lockDesc: "Dieser BulkHash-Bericht ist Ende-zu-Ende mit AES-256-GCM verschlüsselt. Gib das Passwort ein, um ihn lokal im Browser zu entschlüsseln.",
      lockHintPrefix: "Hinweis:",
      lockPasswordPlaceholder: "Bericht-Passwort eingeben…",
      lockShow: "Anzeigen",
      lockHide: "Verbergen",
      lockUnlock: "Bericht entsperren",
      lockUnlocking: "Entschlüssele…",
      lockEmptyErr: "Bitte ein Passwort eingeben.",
      lockWrongErr: "Falsches Passwort oder beschädigte Berichtsdaten.",
      lockFooterCrypto: "AES-256-GCM · PBKDF2-HMAC-SHA256 · Lokale Offline-Entschlüsselung",
      statusAdded: "+ Hinzugefügt",
      statusModified: "~ Geändert",
      statusRemoved: "− Gelöscht",
      statusError: "! Fehler",
      statusUnchanged: "= Unverändert"
    }
  };

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function readJsonTag(id) {
    const node = document.getElementById(id);
    if (!node || !node.textContent) return null;
    return JSON.parse(node.textContent);
  }

  function b64ToBytes(b64) {
    const bin = atob(b64);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }

  function copyText(text, btn, t) {
    const done = () => {
      const prev = btn.textContent;
      btn.textContent = t.copied;
      btn.classList.add("is-copied");
      setTimeout(() => {
        btn.textContent = prev;
        btn.classList.remove("is-copied");
      }, 1300);
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(done).catch(() => fallbackCopy(text, done));
    } else {
      fallbackCopy(text, done);
    }
  }

  function fallbackCopy(text, onDone) {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    try { document.execCommand("copy"); onDone(); } catch (_) {}
    document.body.removeChild(ta);
  }

  function effectiveTheme() {
    const cur = document.documentElement.getAttribute("data-theme") || "system";
    if (cur === "dark" || cur === "light") return cur;
    return window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light";
  }

  function toggleTheme(btn, t) {
    const next = effectiveTheme() === "dark" ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", next);
    if (btn) btn.textContent = next === "dark" ? t.themeLight : t.themeDark;
  }

  async function decryptEnvelope(envelope, password) {
    const enc = new TextEncoder();
    const pwBytes = enc.encode(password);
    const saltBytes = b64ToBytes(envelope.salt);
    const ivBytes = b64ToBytes(envelope.iv);
    const ctBytes = b64ToBytes(envelope.ct);
    const aadStr = "BulkHash:html-report:v" + envelope.v + "|" + envelope.kdf + "|" + envelope.iter + "|" + envelope.salt + "|" + envelope.iv;
    const aadBytes = enc.encode(aadStr);

    if (typeof crypto !== "undefined" && crypto.subtle) {
      const keyMaterial = await crypto.subtle.importKey("raw", pwBytes, "PBKDF2", false, ["deriveKey"]);
      const aesKey = await crypto.subtle.deriveKey(
        { name: "PBKDF2", salt: saltBytes, iterations: envelope.iter, hash: "SHA-256" },
        keyMaterial,
        { name: "AES-GCM", length: 256 },
        false,
        ["decrypt"]
      );
      const plainBuf = await crypto.subtle.decrypt(
        { name: "AES-GCM", iv: ivBytes, additionalData: aadBytes },
        aesKey,
        ctBytes
      );
      return new TextDecoder().decode(plainBuf);
    }

    if (globalThis.__BH_CRYPTO_FALLBACK__) {
      const plainBytes = await globalThis.__BH_CRYPTO_FALLBACK__.decryptEnvelope(
        pwBytes, saltBytes, ivBytes, aadBytes, ctBytes, envelope.iter
      );
      return new TextDecoder().decode(plainBytes);
    }

    throw new Error("Web Crypto API unavailable");
  }

  function fmtHash(hash, full) {
    if (!hash) return "—";
    if (full || hash.length <= 12) return hash;
    return hash.slice(0, 12) + "…";
  }

  function renderReport(root, data, config, onRelock) {
    root.textContent = "";
    const locale = data.locale === "de" ? "de" : "en";
    const t = I18N[locale];
    const numFmt = new Intl.NumberFormat(locale === "de" ? "de-DE" : "en-US");
    document.title = data.title;

    const shell = el("div", "page-shell");

    // Topbar
    const topbar = el("header", "topbar");
    const titleBox = el("div");
    const brandRow = el("div", "brand-row");
    brandRow.appendChild(el("span", "brand-badge", t.brand));
    brandRow.appendChild(el("span", "mode-badge", data.is_live_comparison ? t.modeLive : t.modeSnapshot));
    if (config.encrypted) {
      brandRow.appendChild(el("span", "enc-badge", t.encryptedBadge));
    }
    titleBox.appendChild(brandRow);
    titleBox.appendChild(el("h1", "report-title", data.title));
    titleBox.appendChild(el("p", "report-subtitle", t.generatedAt + ": " + data.generated_at_utc));
    topbar.appendChild(titleBox);

    const actions = el("div", "topbar-actions");
    const themeBtn = el("button", "btn", effectiveTheme() === "dark" ? t.themeLight : t.themeDark);
    themeBtn.type = "button";
    themeBtn.addEventListener("click", () => toggleTheme(themeBtn, t));
    actions.appendChild(themeBtn);

    const printBtn = el("button", "btn", t.print);
    printBtn.type = "button";
    printBtn.addEventListener("click", () => window.print());
    actions.appendChild(printBtn);

    if (onRelock) {
      const lockBtn = el("button", "btn", t.lock);
      lockBtn.type = "button";
      lockBtn.addEventListener("click", () => onRelock());
      actions.appendChild(lockBtn);
    }
    topbar.appendChild(actions);
    shell.appendChild(topbar);

    // Optional notices
    if (data.diff_truncated) {
      shell.appendChild(el("div", "notice-banner is-warning", t.truncatedDiffNotice));
    }
    if (data.active_filter_summary) {
      shell.appendChild(el("div", "notice-banner", t.activeFilterPrefix + " " + data.active_filter_summary));
    }
    if (data.truncated_entries > 0) {
      shell.appendChild(
        el("div", "notice-banner", t.previewTruncatedNotice.replace("{omitted}", numFmt.format(data.truncated_entries)))
      );
    }

    // Sides card
    const sidesCard = el("section", "card");
    const sidesGrid = el("div", "sides-grid");
    const renderSide = (labelText, side) => {
      const box = el("div", "side-box");
      box.appendChild(el("div", "side-label", labelText));
      box.appendChild(el("div", "side-name mono", side.display_name));
      const meta = el("div", "side-meta");
      if (side.algorithm) meta.appendChild(el("span", "", t.metaAlgo + ": " + side.algorithm));
      if (side.os) meta.appendChild(el("span", "", t.metaOs + ": " + side.os));
      if (side.date_utc) meta.appendChild(el("span", "", t.metaDate + ": " + side.date_utc));
      if (meta.childNodes.length > 0) box.appendChild(meta);
      return box;
    };
    sidesGrid.appendChild(renderSide(t.beforeSide, data.left_side));
    sidesGrid.appendChild(renderSide(t.afterSide, data.right_side));
    sidesCard.appendChild(sidesGrid);
    shell.appendChild(sidesCard);

    // State for interactive filtering
    const allStatuses = ["added", "modified", "removed", "error", "unchanged"];
    const presentStatuses = new Set(data.entries.map((e) => e.status));
    const activeStatuses = new Set(allStatuses.filter((s) => presentStatuses.has(s)));
    let searchQuery = "";
    let groupByFolder = Boolean(data.default_group_by_folder);
    let showFullHashes = Boolean(data.full_hashes);
    let pageLimit = 250;

    // KPI Summary Cards
    const kpiGrid = el("section", "kpi-grid");
    const kpiButtons = new Map();
    const statusDefs = [
      { key: "added", label: t.kpiAdded, count: data.summary.added, tone: "tone-added" },
      { key: "modified", label: t.kpiModified, count: data.summary.modified, tone: "tone-modified" },
      { key: "removed", label: t.kpiRemoved, count: data.summary.removed, tone: "tone-removed" },
      { key: "error", label: t.kpiError, count: data.summary.error, tone: "tone-error" },
      { key: "unchanged", label: t.kpiUnchanged, count: data.summary.unchanged, tone: "tone-unchanged" }
    ];
    for (const def of statusDefs) {
      const btn = el("button", "kpi-card " + def.tone);
      btn.type = "button";
      btn.appendChild(el("span", "kpi-label", def.label));
      btn.appendChild(el("span", "kpi-value mono", numFmt.format(def.count)));
      btn.addEventListener("click", () => {
        if (activeStatuses.size === 1 && activeStatuses.has(def.key)) {
          allStatuses.forEach((s) => { if (presentStatuses.has(s)) activeStatuses.add(s); });
        } else {
          activeStatuses.clear();
          activeStatuses.add(def.key);
        }
        pageLimit = 250;
        syncFiltersAndRender();
      });
      kpiButtons.set(def.key, btn);
      kpiGrid.appendChild(btn);
    }
    const totalChangesCard = el("div", "kpi-card");
    totalChangesCard.appendChild(el("span", "kpi-label", t.kpiTotalChanges));
    totalChangesCard.appendChild(el("span", "kpi-value mono", numFmt.format(data.summary.total_changes)));
    kpiGrid.appendChild(totalChangesCard);

    const affectedDirsCard = el("div", "kpi-card");
    affectedDirsCard.appendChild(el("span", "kpi-label", t.kpiAffectedDirs));
    affectedDirsCard.appendChild(el("span", "kpi-value mono", numFmt.format(data.summary.affected_directories)));
    kpiGrid.appendChild(affectedDirsCard);
    shell.appendChild(kpiGrid);

    // Storage Impact card
    if (data.storage) {
      const st = data.storage;
      const stCard = el("section", "card");
      stCard.appendChild(el("h2", "card-title", t.storageHeading));
      const stGrid = el("div", "storage-grid");
      const addSt = (label, val, cls) => {
        const item = el("div", "storage-item");
        item.appendChild(el("div", "storage-label", label));
        item.appendChild(el("div", "storage-val mono" + (cls ? " " + cls : ""), val));
        stGrid.appendChild(item);
      };
      addSt(t.storageBefore, st.left_total_display);
      addSt(t.storageAfter, st.right_total_display);
      addSt(t.storageNetDelta, st.net_delta_display, st.net_delta_sign > 0 ? "is-pos" : st.net_delta_sign < 0 ? "is-neg" : "");
      addSt("+ " + t.storageAdded, "+" + st.added_display, "is-pos");
      addSt("− " + t.storageRemoved, "−" + st.removed_display, "is-neg");
      addSt("~ " + t.storageModifiedDelta, st.modified_delta_display);
      stCard.appendChild(stGrid);

      const barSum = st.added_bytes + st.removed_bytes + Math.abs(st.modified_delta_bytes);
      if (barSum > 0) {
        const bar = el("div", "storage-bar");
        const addSeg = (cls, bytes) => {
          if (bytes <= 0) return;
          const seg = el("div", cls);
          seg.style.width = ((bytes / barSum) * 100).toFixed(2) + "%";
          bar.appendChild(seg);
        };
        addSeg("storage-bar-added", st.added_bytes);
        addSeg("storage-bar-modified", Math.abs(st.modified_delta_bytes));
        addSeg("storage-bar-removed", st.removed_bytes);
        stCard.appendChild(bar);
      }
      if (st.has_unknown_sizes) {
        stCard.appendChild(el("p", "sub-detail", t.storageUnknownNote));
      }
      shell.appendChild(stCard);
    }

    // Warnings card
    if (data.warnings && data.warnings.length > 0) {
      const wCard = el("section", "card");
      wCard.appendChild(el("h2", "card-title", t.warningsHeading + " (" + numFmt.format(data.warnings.length) + ")"));
      const ul = el("ul", "warning-list");
      for (const w of data.warnings) {
        const li = el("li", "warning-item");
        const sevCls = w.severity === "critical" ? "sev-critical" : w.severity === "warning" ? "sev-warning" : "sev-info";
        const sevTxt = w.severity === "critical" ? t.sevCritical : w.severity === "warning" ? t.sevWarning : t.sevInfo;
        li.appendChild(el("span", "sev-pill " + sevCls, sevTxt));
        li.appendChild(el("span", "", w.message));
        ul.appendChild(li);
      }
      wCard.appendChild(ul);
      shell.appendChild(wCard);
    }

    // File changes section
    const filesCard = el("section", "card");
    filesCard.appendChild(el("h2", "card-title", t.filesHeading));

    const toolbar = el("div", "toolbar");
    const searchWrap = el("div", "search-wrap");
    const searchInput = el("input", "search-input");
    searchInput.type = "search";
    searchInput.placeholder = t.searchPlaceholder;
    searchInput.setAttribute("aria-label", t.searchPlaceholder);
    const clearBtn = el("button", "search-clear hidden", "×");
    clearBtn.type = "button";
    searchInput.addEventListener("input", () => {
      searchQuery = searchInput.value.trim().toLowerCase();
      clearBtn.classList.toggle("hidden", !searchQuery);
      pageLimit = 250;
      syncFiltersAndRender();
    });
    clearBtn.addEventListener("click", () => {
      searchInput.value = "";
      searchQuery = "";
      clearBtn.classList.add("hidden");
      pageLimit = 250;
      syncFiltersAndRender();
      searchInput.focus();
    });
    searchWrap.appendChild(searchInput);
    searchWrap.appendChild(clearBtn);
    toolbar.appendChild(searchWrap);

    const filterRow = el("div", "filter-row");
    const chipButtons = new Map();
    const chipLabels = {
      added: t.statusAdded,
      modified: t.statusModified,
      removed: t.statusRemoved,
      error: t.statusError,
      unchanged: t.statusUnchanged
    };
    for (const stKey of allStatuses) {
      if (!presentStatuses.has(stKey)) continue;
      const chip = el("button", "chip tone-" + stKey);
      chip.type = "button";
      const labelSpan = el("span", "", chipLabels[stKey]);
      const countSpan = el("span", "mono", "0");
      chip.appendChild(labelSpan);
      chip.appendChild(countSpan);
      chip.addEventListener("click", () => {
        if (activeStatuses.has(stKey)) activeStatuses.delete(stKey);
        else activeStatuses.add(stKey);
        pageLimit = 250;
        syncFiltersAndRender();
      });
      chipButtons.set(stKey, { chip, countSpan });
      filterRow.appendChild(chip);
    }
    toolbar.appendChild(filterRow);

    const toolbarRight = el("div", "toolbar-right");
    const viewSeg = el("div", "seg-group");
    const flatBtn = el("button", "seg-item", t.viewFlat);
    flatBtn.type = "button";
    const groupBtn = el("button", "seg-item", t.viewGrouped);
    groupBtn.type = "button";
    flatBtn.addEventListener("click", () => { groupByFolder = false; syncFiltersAndRender(); });
    groupBtn.addEventListener("click", () => { groupByFolder = true; syncFiltersAndRender(); });
    viewSeg.appendChild(flatBtn);
    viewSeg.appendChild(groupBtn);
    toolbarRight.appendChild(viewSeg);

    if (data.include_hashes) {
      const hashBtn = el("button", "btn", showFullHashes ? t.hashesShort : t.hashesFull);
      hashBtn.type = "button";
      hashBtn.addEventListener("click", () => {
        showFullHashes = !showFullHashes;
        hashBtn.textContent = showFullHashes ? t.hashesShort : t.hashesFull;
        syncFiltersAndRender();
      });
      toolbarRight.appendChild(hashBtn);
    }
    toolbar.appendChild(toolbarRight);
    filesCard.appendChild(toolbar);

    const tableMeta = el("div", "table-meta");
    const tableMetaText = el("span");
    tableMeta.appendChild(tableMetaText);
    filesCard.appendChild(tableMeta);

    const entriesContainer = el("div");
    filesCard.appendChild(entriesContainer);

    const loadMoreRow = el("div", "load-more-row");
    filesCard.appendChild(loadMoreRow);
    shell.appendChild(filesCard);

    // Footer
    const footer = el("footer", "report-footer");
    footer.appendChild(el("span", "", t.footerGenerated + " · " + data.generated_at_utc));
    footer.appendChild(el("span", "mono", numFmt.format(data.summary.total_files) + " " + t.kpiTotalFiles));
    shell.appendChild(footer);

    root.appendChild(shell);

    function buildTable(rows) {
      const scroll = el("div", "table-scroll");
      const table = el("table", "report-table");
      const thead = document.createElement("thead");
      const headRow = document.createElement("tr");
      headRow.appendChild(el("th", "", t.colStatus));
      headRow.appendChild(el("th", "", t.colFile));
      if (data.include_sizes) headRow.appendChild(el("th", "", t.colSize));
      if (data.include_timestamps) headRow.appendChild(el("th", "", t.colModifiedUtc));
      if (data.include_hashes) headRow.appendChild(el("th", "", t.colHash));
      thead.appendChild(headRow);
      table.appendChild(thead);

      const tbody = document.createElement("tbody");
      for (const entry of rows) {
        const tr = document.createElement("tr");
        const stTd = document.createElement("td");
        stTd.appendChild(el("span", "status-badge status-" + entry.status, chipLabels[entry.status] || entry.status));
        tr.appendChild(stTd);

        const pathTd = document.createElement("td");
        const pathCell = el("div", "path-cell");
        const pathCol = el("div");
        pathCol.appendChild(el("span", "path-text mono", entry.path));
        if (entry.detail) pathCol.appendChild(el("span", "sub-detail", entry.detail));
        if (entry.error) pathCol.appendChild(el("span", "sub-detail", entry.error));
        pathCell.appendChild(pathCol);
        const cpPath = el("button", "copy-mini", t.copy);
        cpPath.type = "button";
        cpPath.addEventListener("click", () => copyText(entry.path, cpPath, t));
        pathCell.appendChild(cpPath);
        pathTd.appendChild(pathCell);
        tr.appendChild(pathTd);

        if (data.include_sizes) {
          tr.appendChild(el("td", "mono", entry.size_display || "—"));
        }
        if (data.include_timestamps) {
          tr.appendChild(el("td", "mono", entry.timestamp_display || "—"));
        }
        if (data.include_hashes) {
          const hashTd = document.createElement("td");
          if (entry.left_hash && entry.right_hash && entry.left_hash !== entry.right_hash) {
            const wrap = el("div");
            const p1 = el("span", "hash-pill mono", fmtHash(entry.left_hash, showFullHashes));
            p1.title = entry.left_hash;
            const arrow = el("span", "", " → ");
            const p2 = el("span", "hash-pill mono", fmtHash(entry.right_hash, showFullHashes));
            p2.title = entry.right_hash;
            const cpH = el("button", "copy-mini", t.copy);
            cpH.type = "button";
            cpH.addEventListener("click", () => copyText(entry.right_hash, cpH, t));
            wrap.appendChild(p1);
            wrap.appendChild(arrow);
            wrap.appendChild(p2);
            wrap.appendChild(cpH);
            hashTd.appendChild(wrap);
          } else {
            const single = entry.right_hash || entry.left_hash;
            if (single) {
              const pill = el("span", "hash-pill mono", fmtHash(single, showFullHashes));
              pill.title = single;
              const cpH = el("button", "copy-mini", t.copy);
              cpH.type = "button";
              cpH.addEventListener("click", () => copyText(single, cpH, t));
              hashTd.appendChild(pill);
              hashTd.appendChild(cpH);
            } else {
              hashTd.textContent = "—";
            }
          }
          tr.appendChild(hashTd);
        }
        tbody.appendChild(tr);
      }
      table.appendChild(tbody);
      scroll.appendChild(table);
      return scroll;
    }

    function syncFiltersAndRender() {
      flatBtn.classList.toggle("is-active", !groupByFolder);
      groupBtn.classList.toggle("is-active", groupByFolder);

      const searchMatched = data.entries.filter((entry) => {
        if (!searchQuery) return true;
        return (
          entry.path.toLowerCase().includes(searchQuery) ||
          (entry.detail && entry.detail.toLowerCase().includes(searchQuery)) ||
          (entry.error && entry.error.toLowerCase().includes(searchQuery)) ||
          (entry.left_hash && entry.left_hash.toLowerCase().includes(searchQuery)) ||
          (entry.right_hash && entry.right_hash.toLowerCase().includes(searchQuery))
        );
      });

      const countsByStatus = { added: 0, modified: 0, removed: 0, error: 0, unchanged: 0 };
      for (const e of searchMatched) countsByStatus[e.status] = (countsByStatus[e.status] || 0) + 1;

      for (const [k, obj] of chipButtons.entries()) {
        obj.chip.classList.toggle("is-active", activeStatuses.has(k));
        obj.countSpan.textContent = numFmt.format(countsByStatus[k] || 0);
      }
      for (const [k, btn] of kpiButtons.entries()) {
        btn.classList.toggle("is-active", activeStatuses.size === 1 && activeStatuses.has(k));
      }

      const filtered = searchMatched.filter((e) => activeStatuses.has(e.status));
      const visible = filtered.slice(0, pageLimit);

      tableMetaText.textContent = t.showingCount
        .replace("{shown}", numFmt.format(visible.length))
        .replace("{total}", numFmt.format(filtered.length));

      entriesContainer.textContent = "";
      loadMoreRow.textContent = "";

      if (data.entries.length === 0) {
        const msg = data.is_identical ? t.identicalNotice : t.emptyFilterNotice;
        entriesContainer.appendChild(el("div", data.is_identical ? "notice-banner is-success" : "empty-box", msg));
        return;
      }

      if (visible.length === 0) {
        entriesContainer.appendChild(el("div", "empty-box", t.emptyFilterNotice));
        return;
      }

      if (!groupByFolder) {
        entriesContainer.appendChild(buildTable(visible));
      } else {
        const groups = new Map();
        for (const e of visible) {
          const folder = e.folder || "";
          if (!groups.has(folder)) groups.set(folder, []);
          groups.get(folder).push(e);
        }
        for (const [folder, rows] of groups.entries()) {
          const det = document.createElement("details");
          det.className = "folder-group";
          det.open = true;
          const sum = el("summary", "folder-summary");
          sum.appendChild(el("span", "mono", folder ? folder + "/" : t.rootFolder));
          sum.appendChild(el("span", "folder-count mono", numFmt.format(rows.length)));
          det.appendChild(sum);
          det.appendChild(buildTable(rows));
          entriesContainer.appendChild(det);
        }
      }

      const remaining = filtered.length - visible.length;
      if (remaining > 0) {
        const step = Math.min(250, remaining);
        const moreBtn = el("button", "btn", t.loadMore.replace("{count}", numFmt.format(step)));
        moreBtn.type = "button";
        moreBtn.addEventListener("click", () => {
          pageLimit += 250;
          syncFiltersAndRender();
        });
        loadMoreRow.appendChild(moreBtn);

        if (remaining > step) {
          const allBtn = el("button", "btn", t.showAll.replace("{count}", numFmt.format(filtered.length)));
          allBtn.type = "button";
          allBtn.addEventListener("click", () => {
            pageLimit = filtered.length;
            syncFiltersAndRender();
          });
          loadMoreRow.appendChild(allBtn);
        }
      }
    }

    syncFiltersAndRender();
  }

  function renderLockScreen(root, config, envelope) {
    root.textContent = "";
    const locale = config.locale === "de" ? "de" : "en";
    const t = I18N[locale];
    document.title = t.brand + " — " + t.lockTitle;

    const shell = el("main", "lock-shell");
    const card = el("section", "lock-card");

    const iconWrap = el("div", "lock-icon-wrap");
    iconWrap.innerHTML =
      '<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="3" y="11" width="18" height="11" rx="2" ry="2"></rect><path d="M7 11V7a5 5 0 0 1 10 0v4"></path></svg>';
    card.appendChild(iconWrap);

    card.appendChild(el("h1", "lock-title", t.lockTitle));
    card.appendChild(el("p", "lock-desc", t.lockDesc));

    if (config.password_hint) {
      const hintBox = el("div", "lock-hint");
      hintBox.appendChild(el("strong", "", t.lockHintPrefix + " "));
      hintBox.appendChild(document.createTextNode(config.password_hint));
      card.appendChild(hintBox);
    }

    const form = document.createElement("form");
    const pwWrap = el("div", "pw-field-wrap");
    const pwInput = el("input", "pw-input");
    pwInput.type = "password";
    pwInput.autocomplete = "current-password";
    pwInput.placeholder = t.lockPasswordPlaceholder;
    pwInput.setAttribute("aria-label", t.lockPasswordPlaceholder);

    const toggleBtn = el("button", "pw-toggle", t.lockShow);
    toggleBtn.type = "button";
    toggleBtn.addEventListener("click", () => {
      const showing = pwInput.type === "text";
      pwInput.type = showing ? "password" : "text";
      toggleBtn.textContent = showing ? t.lockShow : t.lockHide;
      pwInput.focus();
    });
    pwWrap.appendChild(pwInput);
    pwWrap.appendChild(toggleBtn);
    form.appendChild(pwWrap);

    const errBox = el("p", "lock-error hidden");
    errBox.setAttribute("role", "alert");
    form.appendChild(errBox);

    const submitBtn = el("button", "btn btn-primary lock-submit", t.lockUnlock);
    submitBtn.type = "submit";
    form.appendChild(submitBtn);

    let busy = false;
    form.addEventListener("submit", async (ev) => {
      ev.preventDefault();
      if (busy) return;
      const pw = pwInput.value;
      if (!pw) {
        errBox.textContent = t.lockEmptyErr;
        errBox.classList.remove("hidden");
        pwInput.focus();
        return;
      }
      busy = true;
      errBox.classList.add("hidden");
      submitBtn.disabled = true;
      submitBtn.textContent = t.lockUnlocking;
      try {
        const plainJson = await decryptEnvelope(envelope, pw);
        const reportData = JSON.parse(plainJson);
        pwInput.value = "";
        renderReport(root, reportData, config, () => renderLockScreen(root, config, envelope));
      } catch (_) {
        errBox.textContent = t.lockWrongErr;
        errBox.classList.remove("hidden");
        pwInput.select();
      } finally {
        busy = false;
        submitBtn.disabled = false;
        submitBtn.textContent = t.lockUnlock;
      }
    });

    card.appendChild(form);

    const foot = el("div", "lock-foot");
    foot.appendChild(el("span", "", t.lockFooterCrypto));
    const themeBtn = el("button", "btn", effectiveTheme() === "dark" ? t.themeLight : t.themeDark);
    themeBtn.type = "button";
    themeBtn.addEventListener("click", () => toggleTheme(themeBtn, t));
    foot.appendChild(themeBtn);
    card.appendChild(foot);

    shell.appendChild(card);
    root.appendChild(shell);
    pwInput.focus();
  }

  function bootstrap() {
    const root = document.getElementById("bh-app");
    const config = readJsonTag("bh-report-config");
    if (!root || !config) return;
    document.documentElement.setAttribute("data-theme", config.theme || "system");

    if (config.encrypted) {
      const envelope = readJsonTag("bh-report-encrypted");
      if (envelope) renderLockScreen(root, config, envelope);
    } else {
      const data = readJsonTag("bh-report-data");
      if (data) renderReport(root, data, config, null);
    }
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", bootstrap);
  } else {
    bootstrap();
  }
})();
"#;
