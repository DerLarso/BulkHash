<script lang="ts">
  type FileCategory =
    | "code"
    | "config"
    | "image"
    | "video"
    | "audio"
    | "archive"
    | "document"
    | "binary"
    | "generic";

  type IconTone = "default" | "success" | "warning" | "danger" | "info" | "muted";

  interface Props {
    kind: "folder" | "file";
    name: string;
    expanded?: boolean;
    tone?: IconTone;
  }

  let { kind, name, expanded = false, tone = "default" }: Props = $props();

  const CODE_EXTS = new Set([
    "rs",
    "ts",
    "tsx",
    "mts",
    "cts",
    "js",
    "jsx",
    "mjs",
    "cjs",
    "svelte",
    "vue",
    "py",
    "go",
    "java",
    "kt",
    "kts",
    "c",
    "cc",
    "cpp",
    "cxx",
    "h",
    "hh",
    "hpp",
    "cs",
    "php",
    "rb",
    "swift",
    "zig",
    "lua",
    "sh",
    "bash",
    "zsh",
    "fish",
    "ps1",
    "bat",
    "cmd",
    "sql",
    "html",
    "htm",
    "css",
    "scss",
    "sass",
    "less",
  ]);

  const CONFIG_EXTS = new Set([
    "json",
    "jsonc",
    "json5",
    "toml",
    "yaml",
    "yml",
    "xml",
    "ini",
    "cfg",
    "conf",
    "env",
    "lock",
    "csv",
    "tsv",
    "properties",
  ]);

  const IMAGE_EXTS = new Set([
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "svg",
    "bmp",
    "ico",
    "avif",
    "tif",
    "tiff",
    "psd",
    "heic",
    "raw",
  ]);

  const VIDEO_EXTS = new Set(["mp4", "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "mpeg", "mpg"]);

  const AUDIO_EXTS = new Set(["mp3", "wav", "flac", "ogg", "aac", "m4a", "opus", "wma", "mid", "midi"]);

  const ARCHIVE_EXTS = new Set([
    "zip",
    "tar",
    "gz",
    "tgz",
    "bz2",
    "xz",
    "7z",
    "rar",
    "zst",
    "lz4",
    "iso",
    "hashed",
  ]);

  const DOCUMENT_EXTS = new Set([
    "md",
    "markdown",
    "txt",
    "pdf",
    "doc",
    "docx",
    "odt",
    "rtf",
    "log",
    "rst",
    "tex",
  ]);

  const BINARY_EXTS = new Set([
    "exe",
    "dll",
    "so",
    "dylib",
    "bin",
    "appimage",
    "deb",
    "rpm",
    "msi",
    "wasm",
    "o",
    "a",
    "lib",
    "class",
    "jar",
    "apk",
    "dmg",
  ]);

  function getExtension(fileName: string): string {
    const trimmed = fileName.trim().toLowerCase();
    const dot = trimmed.lastIndexOf(".");
    if (dot <= 0 || dot === trimmed.length - 1) {
      return "";
    }
    return trimmed.slice(dot + 1);
  }

  const category = $derived.by<FileCategory>(() => {
    if (kind === "folder") {
      return "generic";
    }
    const ext = getExtension(name);
    if (!ext) {
      const lower = name.trim().toLowerCase();
      if (lower === "dockerfile" || lower === "makefile" || lower === "justfile") {
        return "code";
      }
      if (lower.startsWith(".env") || lower.endsWith("rc") || lower === "license") {
        return "config";
      }
      return "generic";
    }
    if (CODE_EXTS.has(ext)) return "code";
    if (CONFIG_EXTS.has(ext)) return "config";
    if (IMAGE_EXTS.has(ext)) return "image";
    if (VIDEO_EXTS.has(ext)) return "video";
    if (AUDIO_EXTS.has(ext)) return "audio";
    if (ARCHIVE_EXTS.has(ext)) return "archive";
    if (DOCUMENT_EXTS.has(ext)) return "document";
    if (BINARY_EXTS.has(ext)) return "binary";
    return "generic";
  });
</script>

<span
  class="ft-icon kind-{kind} cat-{category} tone-{tone}"
  aria-hidden="true"
>
  {#if kind === "folder"}
    {#if expanded}
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
        <path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2" />
      </svg>
    {:else}
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
        <path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z" />
      </svg>
    {/if}
  {:else if tone === "danger"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
      <polyline points="14 2 14 8 20 8" />
      <line x1="12" x2="12" y1="11.5" y2="15" />
      <line x1="12" x2="12.01" y1="18" y2="18" />
    </svg>
  {:else if category === "code"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
      <polyline points="14 2 14 8 20 8" />
      <path d="m10 13-2 2 2 2" />
      <path d="m14 17 2-2-2-2" />
    </svg>
  {:else if category === "config"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
      <polyline points="14 2 14 8 20 8" />
      <path d="M10 12a1 1 0 0 0-1 1v1a1 1 0 0 1-1 1 1 1 0 0 1 1 1v1a1 1 0 0 0 1 1" />
      <path d="M14 18a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1 1 1 0 0 1-1-1v-1a1 1 0 0 0-1-1" />
    </svg>
  {:else if category === "image"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <rect x="3" y="3" width="18" height="18" rx="2" />
      <circle cx="9" cy="9" r="2" />
      <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" />
    </svg>
  {:else if category === "video"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <rect x="2" y="4" width="20" height="16" rx="2" />
      <polygon points="10 9 15 12 10 15 10 9" />
    </svg>
  {:else if category === "audio"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <path d="M9 18V5l12-2v13" />
      <circle cx="6" cy="18" r="3" />
      <circle cx="18" cy="16" r="3" />
    </svg>
  {:else if category === "archive"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <path d="M21 8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16Z" />
      <path d="m3.3 7 8.7 5 8.7-5" />
      <path d="M12 22V12" />
    </svg>
  {:else if category === "document"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
      <polyline points="14 2 14 8 20 8" />
      <line x1="8" x2="16" y1="13" y2="13" />
      <line x1="8" x2="14" y1="17" y2="17" />
    </svg>
  {:else if category === "binary"}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <rect x="4" y="4" width="16" height="16" rx="2" />
      <path d="m9 9 3 3-3 3" />
      <line x1="13" x2="16" y1="15" y2="15" />
    </svg>
  {:else}
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round">
      <path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z" />
      <polyline points="14 2 14 8 20 8" />
    </svg>
  {/if}
</span>

<style>
  .ft-icon {
    width: 16px;
    height: 16px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    color: var(--text-muted);
  }

  .ft-icon svg {
    width: 15px;
    height: 15px;
  }

  .ft-icon.kind-folder {
    color: var(--accent-text);
  }

  .ft-icon.cat-code {
    color: var(--tone-info);
  }

  .ft-icon.cat-archive {
    color: var(--tone-warning);
  }

  .ft-icon.cat-image,
  .ft-icon.cat-video,
  .ft-icon.cat-audio {
    color: var(--tone-success);
  }

  /* Explicit status tones always win over category tinting */
  .ft-icon.tone-success {
    color: var(--tone-success);
  }

  .ft-icon.tone-warning {
    color: var(--tone-warning);
  }

  .ft-icon.tone-danger {
    color: var(--tone-danger);
  }

  .ft-icon.tone-info {
    color: var(--tone-info);
  }

  .ft-icon.tone-muted {
    color: var(--text-muted);
  }
</style>
