/**
 * Disables browser-like WebView behaviors (native context menus, DevTools shortcuts,
 * page zooming, browser reload/print/save/history navigation, and UI link/icon dragging)
 * so BulkHash behaves like a native desktop application.
 *
 * Designed to be mounted AFTER `shortcuts.attachWindowListener(...)` so app-defined
 * shortcuts (such as `Mod+F` and `Mod+O`) still execute before browser-default fallbacks
 * are suppressed in the bubble phase.
 */

const DEVTOOLS_SHIFT_KEYS = new Set(["i", "j", "c", "k"]);
const DEVTOOLS_SHIFT_CODES = new Set(["KeyI", "KeyJ", "KeyC", "KeyK"]);
const MAC_DEVTOOLS_ALT_KEYS = new Set(["i", "j", "c", "u"]);
const MAC_DEVTOOLS_ALT_CODES = new Set(["KeyI", "KeyJ", "KeyC", "KeyU"]);

const ZOOM_KEYS = new Set(["+", "=", "-", "_", "0"]);
const ZOOM_CODES = new Set([
  "Equal",
  "Minus",
  "Digit0",
  "NumpadAdd",
  "NumpadSubtract",
  "Numpad0",
]);

const BROWSER_CAPTURE_MOD_KEYS = new Set(["r", "p", "s", "g"]);
const BROWSER_CAPTURE_MOD_CODES = new Set(["KeyR", "KeyP", "KeyS", "KeyG"]);

const BROWSER_BUBBLE_MOD_KEYS = new Set(["f", "o", "h", "j", "d"]);
const BROWSER_BUBBLE_MOD_CODES = new Set(["KeyF", "KeyO", "KeyH", "KeyJ", "KeyD"]);

function isDevToolsShortcut(event: KeyboardEvent): boolean {
  const key = event.key.toLowerCase();
  const hasPrimaryMod = event.ctrlKey || event.metaKey;

  if (event.key === "F12" || event.code === "F12") {
    return true;
  }
  if (
    hasPrimaryMod &&
    event.shiftKey &&
    (DEVTOOLS_SHIFT_KEYS.has(key) || DEVTOOLS_SHIFT_CODES.has(event.code))
  ) {
    return true;
  }
  if (
    event.metaKey &&
    event.altKey &&
    (MAC_DEVTOOLS_ALT_KEYS.has(key) || MAC_DEVTOOLS_ALT_CODES.has(event.code))
  ) {
    return true;
  }
  // View source (Ctrl/Cmd+U)
  if (hasPrimaryMod && !event.altKey && (key === "u" || event.code === "KeyU")) {
    return true;
  }
  return false;
}

function isZoomShortcut(event: KeyboardEvent): boolean {
  // Exclude AltGr combinations on Windows (ctrlKey + altKey) so characters like `~` and `}` still work.
  if (!(event.ctrlKey || event.metaKey) || event.altKey) {
    return false;
  }
  return ZOOM_KEYS.has(event.key) || ZOOM_CODES.has(event.code);
}

function isBrowserNavigationOrChromeShortcut(event: KeyboardEvent): boolean {
  const key = event.key.toLowerCase();
  const hasPrimaryMod = event.ctrlKey || event.metaKey;

  if (
    event.key === "F5" ||
    event.code === "F5" ||
    event.key === "F3" ||
    event.code === "F3" ||
    event.key === "F7" ||
    event.code === "F7" ||
    event.key === "BrowserBack" ||
    event.key === "BrowserForward" ||
    event.key === "BrowserRefresh"
  ) {
    return true;
  }
  if (
    event.altKey &&
    !hasPrimaryMod &&
    (event.key === "ArrowLeft" || event.key === "ArrowRight")
  ) {
    return true;
  }
  if (
    hasPrimaryMod &&
    !event.altKey &&
    (BROWSER_CAPTURE_MOD_KEYS.has(key) || BROWSER_CAPTURE_MOD_CODES.has(event.code))
  ) {
    return true;
  }
  return false;
}

export function attachDesktopHardening(): () => void {
  if (typeof window === "undefined") {
    return () => {};
  }

  const onContextMenu = (event: MouseEvent) => {
    const target = event.target;
    if (
      target instanceof Element &&
      target.closest('input, textarea, [contenteditable="true"], [contenteditable=""]')
    ) {
      return;
    }
    event.preventDefault();
  };

  const onWheel = (event: WheelEvent) => {
    if (event.ctrlKey || event.metaKey) {
      event.preventDefault();
    }
  };

  const onGesture = (event: Event) => {
    event.preventDefault();
  };

  const onTouchMove = (event: TouchEvent) => {
    if (event.touches.length > 1) {
      event.preventDefault();
    }
  };

  const onKeyDownCapture = (event: KeyboardEvent) => {
    if (isDevToolsShortcut(event)) {
      event.preventDefault();
      event.stopImmediatePropagation();
      return;
    }
    if (isZoomShortcut(event)) {
      event.preventDefault();
      event.stopPropagation();
    }
  };

  const onKeyDownBubble = (event: KeyboardEvent) => {
    if (event.defaultPrevented) {
      return;
    }
    if (isBrowserNavigationOrChromeShortcut(event)) {
      event.preventDefault();
      return;
    }
    if (!(event.ctrlKey || event.metaKey) || event.altKey) {
      return;
    }
    const key = event.key.toLowerCase();
    if (BROWSER_BUBBLE_MOD_KEYS.has(key) || BROWSER_BUBBLE_MOD_CODES.has(event.code)) {
      event.preventDefault();
    }
  };

  const onMouseBackForward = (event: MouseEvent) => {
    if (event.button === 3 || event.button === 4) {
      event.preventDefault();
    }
  };

  const onAuxClick = (event: MouseEvent) => {
    if (event.button === 1 || event.button === 3 || event.button === 4) {
      event.preventDefault();
    }
  };

  const onDragStart = (event: DragEvent) => {
    const target = event.target;
    if (
      target instanceof Element &&
      target.closest('[draggable="true"], input, textarea, [contenteditable="true"]')
    ) {
      return;
    }
    event.preventDefault();
  };

  window.addEventListener("contextmenu", onContextMenu, { capture: true });
  window.addEventListener("wheel", onWheel, { passive: false, capture: true });
  window.addEventListener("gesturestart", onGesture, { passive: false, capture: true });
  window.addEventListener("gesturechange", onGesture, { passive: false, capture: true });
  window.addEventListener("gestureend", onGesture, { passive: false, capture: true });
  window.addEventListener("touchmove", onTouchMove, { passive: false, capture: true });
  window.addEventListener("keydown", onKeyDownCapture, { capture: true });
  window.addEventListener("keydown", onKeyDownBubble);
  window.addEventListener("mousedown", onMouseBackForward, { capture: true });
  window.addEventListener("mouseup", onMouseBackForward, { capture: true });
  window.addEventListener("auxclick", onAuxClick, { capture: true });
  window.addEventListener("dragstart", onDragStart, { capture: true });

  return () => {
    window.removeEventListener("contextmenu", onContextMenu, { capture: true });
    window.removeEventListener("wheel", onWheel, { capture: true });
    window.removeEventListener("gesturestart", onGesture, { capture: true });
    window.removeEventListener("gesturechange", onGesture, { capture: true });
    window.removeEventListener("gestureend", onGesture, { capture: true });
    window.removeEventListener("touchmove", onTouchMove, { capture: true });
    window.removeEventListener("keydown", onKeyDownCapture, { capture: true });
    window.removeEventListener("keydown", onKeyDownBubble);
    window.removeEventListener("mousedown", onMouseBackForward, { capture: true });
    window.removeEventListener("mouseup", onMouseBackForward, { capture: true });
    window.removeEventListener("auxclick", onAuxClick, { capture: true });
    window.removeEventListener("dragstart", onDragStart, { capture: true });
  };
}
