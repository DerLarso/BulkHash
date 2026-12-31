# BulkHash

High-performance desktop application for directory snapshot hashing, integrity verification, and visual diff comparison.

## Description

BulkHash is a desktop app built with **Tauri v2**, **Rust** (Edition 2024), and **Svelte 5 / SvelteKit / TypeScript**, developed primarily for **Windows** and **Linux** (macOS support has lower priority). It hashes individual files or entire directory trees in parallel across CPU cores, stores results in verifiable `.hashed` snapshot archives, and lets you inspect, compare, and export changes with a fast virtualized UI. This project was built with the assistance of AI.

Key capabilities:

* **Parallel Hashing & Scanning**
  * Supports `BLAKE3` (default), `SHA-256`, `SHA-512`, `MD5`, `xxHash64`, `xxHash3`, and `xxHash128`
  * Multithreaded scanning via Rayon with configurable thread count and 256 KiB read buffers
  * Pause, resume, and cancel running scans; filter symlinks, hidden files, and ignore patterns
  * Inspect scans immediately in memory ("Session only") or write verified `.hashed` archives to disk
  * Optional read-only elevated scanning on Linux (`pkexec`) and Windows (UAC + `SeBackupPrivilege`)
* **`.hashed` Snapshot Format**
  * ZIP-based container (`meta.json`, `hash.sha256`, and `tree.json` or `tree.enc`) with SHA-256 tamper verification
  * Configurable ZIP compression presets (`None`, `Fast`, `Balanced`, `Best`)
  * Optional password encryption using **AES-256-GCM** and **Argon2id** (compress-before-encrypt with zeroized secrets)
* **Diff Engine & Analysis**
  * Compare two `.hashed` snapshots or perform a live comparison of a snapshot against a folder on disk
  * Save live comparison results directly as a `.hashed` snapshot without rescanning
  * Classifies entries as `unchanged`, `modified`, `added`, `removed`, or `error` with folder status propagation and size/count statistics
  * Built-in duplicate finder and bitrot/integrity check (detects hash mismatches when modification times are unchanged)
* **Export & Reporting**
  * **Markdown** changelog (DE/EN locales)
  * **HTML** standalone report with optional password protection (`AES-256-GCM` + `PBKDF2-HMAC-SHA256`, 600,000 iterations, decrypted directly in the browser)
  * **CSV** export with configurable delimiter
  * **JSON** versioned streaming export
* **Desktop Experience**
  * Six views: Dashboard, Scanner, Explorer, Diff (Unified & Side-by-Side), System Monitor (CPU, RAM, read speed), and Settings
  * Virtual scrolling for large trees (`>100,000` files), real-time search, status filters, file detail inspector, copy-to-clipboard, and reveal in OS file manager
  * Drag & drop, `.hashed` file association, native dialogs, OS notifications, single-instance handling, Dark/Light/System mode with selectable theme presets (e.g., Catppuccin, Nord, Rosé Pine, Midnight Slate), selectable UI font presets, optional custom window titlebar, German & English UI, and keyboard shortcuts (`Mod+1`–`5`, `Mod+,`, `Mod+B`, `Mod+O`, `Mod+F`, `Esc`)

## Getting Started

### Dependencies

* **Rust** toolchain supporting Edition 2024
* **Bun** (frontend package manager and script runner)
* **Tauri v2 system prerequisites** for your platform (e.g., WebView2 / MSVC Build Tools on Windows, WebKitGTK and GTK3 development packages on Linux, or Xcode Command Line Tools on macOS)
* **Optional (Linux):** `pkexec` installed in `/usr/bin/pkexec`, `/bin/pkexec`, or `/usr/local/bin/pkexec` for elevated read-only directory scans

### Installing

* Clone the repository and install frontend dependencies:

```bash
git clone https://github.com/DerLarso/BulkHash.git
cd BulkHash/app
bun install
```

### Executing program

* Start the app in development mode (from `app/`):

```bash
bun run tauri dev
```

* Run frontend type and Svelte checks (from `app/`):

```bash
bun run check
```

* Run backend integration tests (from the repository root):

```bash
cargo test --workspace
```

* Build a production bundle (from `app/`):

```bash
bun run tauri build
```

* **CLI & single-instance usage:** Passing a folder, file, or `.hashed` archive as a command-line argument forwards it to the running BulkHash window (or opens it directly on launch):

```bash
./BulkHash /path/to/folder
./BulkHash /path/to/archive.hashed
```

## Help

* **Linux native file dialogs:** BulkHash automatically sets `GTK_USE_PORTAL=1` at startup so XDG Desktop Portal dialogs are used when available. If file dialogs behave unexpectedly on your desktop environment, disable it manually:

```bash
GTK_USE_PORTAL=0 ./BulkHash
```

* **Linux / NVIDIA rendering issues:**
  * On **Wayland**, if WebKitGTK encounters explicit-sync or DMABUF rendering crashes, launch with:

```bash
__NV_DISABLE_EXPLICIT_SYNC=1 ./BulkHash
```

  * Under **X11 / XWayland** (e.g., `GDK_BACKEND=x11`), if WebKitGTK shows a black window or logs `Failed to create GBM buffer of size ...: Invalid argument`, disable the DMABUF renderer (or run natively under Wayland, which avoids this GBM issue):

```bash
WEBKIT_DISABLE_DMABUF_RENDERER=1 ./BulkHash
```

* **Elevated read-only scans:** On Linux, elevated scanning requires `pkexec` in `/usr/bin`, `/bin`, or `/usr/local/bin`. On Windows, it prompts via UAC and uses `SeBackupPrivilege`. In both cases, the elevated worker runs strictly read-only while snapshot files are written by the normal user.
* **Configuration & settings:** Settings are stored in `~/.config/de.derlarso.BulkHash/settings.json` on Linux and `%APPDATA%\de.derlarso.BulkHash\settings.json` on Windows.
* **Startup failures:** If BulkHash fails to start, it prints the error to `stderr` and writes a log file named `bulkhash-startup-error-<pid>-<timestamp>.log` to your system temporary directory.
* **Encrypted snapshots and HTML reports:** Passwords cannot be recovered if lost.

## Authors

DerLarso
* GitHub: [@DerLarso](https://github.com/DerLarso)

## Version History

* 0.1.0
  * Initial development version

## License

This project is licensed under the MIT License.
