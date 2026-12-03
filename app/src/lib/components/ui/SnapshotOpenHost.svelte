<script lang="ts">
  import { goto } from "$app/navigation";
  import { onMount, tick } from "svelte";
  import {
    formatIpcError,
    isBulkHashIpcError,
    isTauriRuntime,
    loadSnapshot,
    pickSnapshotFile,
  } from "../../api";
  import { getSectionHref } from "../../navigation";
  import { getAppStores } from "../../stores";
  import { getBaseName } from "../../utils/paths";
  import Button from "./Button.svelte";

  interface PasswordPromptState {
    path: string;
    fileName: string;
    password: string;
    showPassword: boolean;
    submitting: boolean;
    error: string | null;
    resolve: (opened: boolean) => void;
  }

  const { app, i18n, settings, shortcuts, workspace } = getAppStores();

  let prompt = $state<PasswordPromptState | null>(null);
  let passwordInput = $state<HTMLInputElement | null>(null);

  async function finalizeLoadedSnapshot(snapshotId: number, fileName: string, migrated: boolean) {
    workspace.selectSnapshot(snapshotId);
    await Promise.all([app.refreshStatus(), settings.reload()]);
    workspace.notify({
      tone: "success",
      title: i18n.t("snapshotOpen.loadedTitle"),
      message: migrated
        ? i18n.t("snapshotOpen.loadedMigratedMessage", { name: fileName })
        : fileName,
    });
    await goto(getSectionHref("explorer"));
  }

  function requestPassword(path: string): Promise<boolean> {
    return new Promise<boolean>((resolve) => {
      prompt = {
        path,
        fileName: getBaseName(path),
        password: "",
        showPassword: false,
        submitting: false,
        error: null,
        resolve,
      };
      void tick().then(() => {
        passwordInput?.focus();
      });
    });
  }

  function cancelPasswordPrompt() {
    if (!prompt || prompt.submitting) {
      return;
    }
    const { resolve } = prompt;
    prompt = null;
    workspace.openingSnapshotPath = null;
    resolve(false);
  }

  async function submitPasswordPrompt(event: SubmitEvent) {
    event.preventDefault();
    if (!prompt || prompt.submitting) {
      return;
    }

    if (prompt.password.length === 0) {
      prompt.error = i18n.t("snapshotOpen.passwordEmpty");
      passwordInput?.focus();
      return;
    }

    prompt.submitting = true;
    prompt.error = null;
    const targetPath = prompt.path;
    const fileName = prompt.fileName;
    const password = prompt.password;

    try {
      const response = await loadSnapshot({
        path: targetPath,
        password,
        include_tree: false,
      });
      const { resolve } = prompt;
      prompt = null;
      workspace.openingSnapshotPath = null;
      await finalizeLoadedSnapshot(response.snapshot_id, fileName, Boolean(response.migration));
      resolve(true);
    } catch (err) {
      if (isBulkHashIpcError(err) && err.kind === "DecryptionFailed") {
        if (prompt) {
          prompt.submitting = false;
          prompt.error = i18n.t("snapshotOpen.passwordWrong");
          passwordInput?.focus();
          passwordInput?.select();
        }
        return;
      }
      if (isBulkHashIpcError(err) && err.kind === "EmptyPassword") {
        if (prompt) {
          prompt.submitting = false;
          prompt.error = i18n.t("snapshotOpen.passwordEmpty");
          passwordInput?.focus();
        }
        return;
      }

      const resolve = prompt?.resolve;
      prompt = null;
      workspace.openingSnapshotPath = null;
      workspace.notify({
        tone: "danger",
        title: i18n.t("snapshotOpen.errorTitle"),
        message: formatIpcError(err),
      });
      resolve?.(false);
    }
  }

  async function openSnapshotFlow(explicitPath?: string): Promise<boolean> {
    if (workspace.openingSnapshotPath !== null || prompt !== null) {
      return false;
    }

    if (!isTauriRuntime()) {
      workspace.notify({
        tone: "info",
        title: i18n.t("snapshotOpen.previewTitle"),
        message: i18n.t("snapshotOpen.previewMessage"),
      });
      return false;
    }

    let targetPath = explicitPath?.trim() || "";
    if (!targetPath) {
      try {
        const picked = await pickSnapshotFile({
          title: i18n.t("snapshotOpen.dialogTitle"),
          default_directory: settings.settings?.default_save_directory ?? undefined,
        });
        if (!picked) {
          return false;
        }
        targetPath = picked;
      } catch (err) {
        workspace.notify({
          tone: "danger",
          title: i18n.t("snapshotOpen.errorTitle"),
          message: formatIpcError(err),
        });
        return false;
      }
    }

    const existing = workspace.findLoadedSnapshotByPath(targetPath);
    if (existing) {
      workspace.selectSnapshot(existing.snapshot_id);
      await goto(getSectionHref("explorer"));
      return true;
    }

    workspace.openingSnapshotPath = targetPath;
    try {
      const response = await loadSnapshot({
        path: targetPath,
        include_tree: false,
      });
      workspace.openingSnapshotPath = null;
      await finalizeLoadedSnapshot(
        response.snapshot_id,
        getBaseName(targetPath),
        Boolean(response.migration),
      );
      return true;
    } catch (err) {
      if (isBulkHashIpcError(err) && err.kind === "PasswordRequired") {
        return requestPassword(targetPath);
      }

      workspace.openingSnapshotPath = null;
      workspace.notify({
        tone: "danger",
        title: i18n.t("snapshotOpen.errorTitle"),
        message: formatIpcError(err),
      });
      return false;
    }
  }

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget) {
      cancelPasswordPrompt();
    }
  }

  onMount(() => {
    const unregister = workspace.registerSnapshotOpener(openSnapshotFlow);
    const unbindOpen = shortcuts.bind("action.openSnapshot", () => {
      void workspace.openSnapshot();
    });
    const unbindCancel = shortcuts.bind("action.cancel", () => {
      if (!prompt) {
        return false;
      }
      cancelPasswordPrompt();
    });

    return () => {
      unregister();
      unbindOpen();
      unbindCancel();
      if (prompt) {
        const { resolve } = prompt;
        prompt = null;
        workspace.openingSnapshotPath = null;
        resolve(false);
      }
    };
  });
</script>

{#if prompt}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="modal-backdrop" onclick={handleBackdropClick}>
    <div
      class="modal-surface"
      role="dialog"
      aria-modal="true"
      aria-labelledby="snapshot-password-title"
      aria-describedby="snapshot-password-desc"
    >
      <div class="modal-header">
        <span class="modal-icon" aria-hidden="true">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
            <rect x="4" y="11" width="16" height="10" rx="2" />
            <path d="M8 11V7a4 4 0 0 1 8 0v4" />
          </svg>
        </span>
        <div class="modal-heading">
          <h2 id="snapshot-password-title" class="modal-title">
            {i18n.t("snapshotOpen.passwordTitle")}
          </h2>
          <p id="snapshot-password-desc" class="modal-subtitle" title={prompt.path}>
            {i18n.t("snapshotOpen.passwordDescription", { name: prompt.fileName })}
          </p>
        </div>
      </div>

      <form class="modal-form" onsubmit={submitPasswordPrompt}>
        <label class="field-label" for="snapshot-password-input">
          {i18n.t("snapshotOpen.passwordLabel")}
        </label>
        <div class="input-group">
          <input
            bind:this={passwordInput}
            id="snapshot-password-input"
            class="password-input"
            type={prompt.showPassword ? "text" : "password"}
            autocomplete="current-password"
            placeholder={i18n.t("snapshotOpen.passwordPlaceholder")}
            disabled={prompt.submitting}
            bind:value={prompt.password}
          />
          <button
            type="button"
            class="visibility-btn"
            aria-label={prompt.showPassword
              ? i18n.t("snapshotOpen.hidePassword")
              : i18n.t("snapshotOpen.showPassword")}
            disabled={prompt.submitting}
            onclick={() => {
              if (prompt) {
                prompt.showPassword = !prompt.showPassword;
              }
            }}
          >
            {#if prompt.showPassword}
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

        {#if prompt.error}
          <p class="error-text" role="alert">{prompt.error}</p>
        {/if}

        <div class="modal-actions">
          <Button variant="ghost" disabled={prompt.submitting} onclick={cancelPasswordPrompt}>
            {i18n.t("common.cancel")}
          </Button>
          <Button type="submit" variant="primary" loading={prompt.submitting}>
            {i18n.t("snapshotOpen.unlockAction")}
          </Button>
        </div>
      </form>
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--space-5);
    background-color: color-mix(in srgb, var(--bg-canvas) 54%, transparent);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    animation: modal-fade-in 150ms ease;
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
    animation: modal-scale-in 170ms cubic-bezier(0.2, 0, 0, 1);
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
    background-color: var(--accent-soft);
    color: var(--accent-text);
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
    letter-spacing: -0.01em;
    color: var(--text-primary);
  }

  .modal-subtitle {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
    transition:
      background-color var(--transition-fast),
      color var(--transition-fast);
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

  @keyframes modal-fade-in {
    from {
      opacity: 0;
    }
    to {
      opacity: 1;
    }
  }

  @keyframes modal-scale-in {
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
    .modal-backdrop,
    .modal-surface {
      animation: none;
    }
  }
</style>
