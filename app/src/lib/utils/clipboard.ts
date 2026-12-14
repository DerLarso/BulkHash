/**
 * Copies `text` to the system clipboard using the Async Clipboard API with a
 * graceful hidden-textarea fallback for restricted WebView environments.
 *
 * Returns `true` when the write succeeded and `false` otherwise.
 */
export async function copyToClipboard(text: string): Promise<boolean> {
  if (!text) {
    return false;
  }

  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fall through to legacy textarea fallback below.
    }
  }

  if (typeof document === "undefined" || !document.body) {
    return false;
  }

  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.setAttribute("readonly", "");
  textarea.style.position = "fixed";
  textarea.style.top = "-9999px";
  textarea.style.left = "-9999px";
  textarea.style.opacity = "0";
  document.body.appendChild(textarea);

  try {
    textarea.focus();
    textarea.select();
    textarea.setSelectionRange(0, text.length);
    return document.execCommand("copy");
  } catch {
    return false;
  } finally {
    document.body.removeChild(textarea);
  }
}

/**
 * Truncates long clipboard values (such as 64-char SHA-256 digests or deep paths)
 * for compact toast notifications while keeping the beginning and end legible.
 */
export function truncateClipboardSnippet(text: string, maxLength = 52): string {
  const singleLine = text.replace(/\s+/g, " ").trim();
  if (singleLine.length <= maxLength) {
    return singleLine;
  }
  const head = Math.ceil((maxLength - 1) * 0.62);
  const tail = maxLength - 1 - head;
  return `${singleLine.slice(0, head)}…${singleLine.slice(singleLine.length - tail)}`;
}
