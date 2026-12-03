import { hasSnapshotExtension, type ClassifiedPathEntry } from "../api";
import { getBaseName } from "../utils/paths";

/** Kind of targets accepted by a `<DropZone>` component. */
export type DropZoneAccept = "any" | "scan" | "snapshot";

/** Real-time visual feedback verdict when dragging items over a drop zone. */
export type DropHoverVerdict = "idle" | "accept" | "redirect" | "reject";

/** Descriptor registered by each mounted `<DropZone>` for native Tauri coordinate hit-testing. */
export interface RegisteredDropZone {
  id: string;
  accept: DropZoneAccept;
  disabled?: () => boolean;
  getElement: () => HTMLElement | null;
  onDrop?: (entries: ClassifiedPathEntry[]) => void | Promise<void>;
}

/** Aggregated preview summary of the items currently being dragged over the window. */
export interface DragHoverSummary {
  total: number;
  snapshotCount: number;
  directoryCount: number;
  fileCount: number;
  unknownCount: number;
  primaryName: string | null;
}

/**
 * Reactive coordinator for native Tauri window drag-and-drop events and mounted `<DropZone>`
 * targets, providing instant hover classification and HiDPI-aware zone hit-testing.
 */
export class DragDropStore {
  isDragging = $state(false);
  isProcessingDrop = $state(false);
  hoveredZoneId = $state<string | null>(null);
  dragPaths = $state<string[]>([]);
  classifiedHover = $state<ClassifiedPathEntry[]>([]);
  isBrowserPreviewDrag = $state(false);

  #zones = new Map<string, RegisteredDropZone>();
  #dragToken = 0;

  readonly hoverSummary = $derived.by<DragHoverSummary>(() => {
    if (this.classifiedHover.length > 0) {
      let snapshotCount = 0;
      let directoryCount = 0;
      let fileCount = 0;
      for (const entry of this.classifiedHover) {
        if (entry.is_snapshot || entry.kind === "snapshot") {
          snapshotCount += 1;
        } else if (entry.kind === "directory") {
          directoryCount += 1;
        } else {
          fileCount += 1;
        }
      }
      return {
        total: this.classifiedHover.length,
        snapshotCount,
        directoryCount,
        fileCount,
        unknownCount: 0,
        primaryName: getBaseName(this.classifiedHover[0].path) || null,
      };
    }

    if (this.dragPaths.length > 0) {
      let snapshotCount = 0;
      let unknownCount = 0;
      for (const raw of this.dragPaths) {
        if (hasSnapshotExtension(raw)) {
          snapshotCount += 1;
        } else {
          unknownCount += 1;
        }
      }
      return {
        total: this.dragPaths.length,
        snapshotCount,
        directoryCount: 0,
        fileCount: 0,
        unknownCount,
        primaryName: getBaseName(this.dragPaths[0]) || null,
      };
    }

    return {
      total: 0,
      snapshotCount: 0,
      directoryCount: 0,
      fileCount: 0,
      unknownCount: 0,
      primaryName: null,
    };
  });

  /** Registers an interactive `<DropZone>` for native Tauri coordinate hit-testing. */
  registerZone(zone: RegisteredDropZone): () => void {
    this.#zones.set(zone.id, zone);
    return () => {
      if (this.#zones.get(zone.id) === zone) {
        this.#zones.delete(zone.id);
        if (this.hoveredZoneId === zone.id) {
          this.hoveredZoneId = null;
        }
      }
    };
  }

  /** Retrieves a currently mounted drop zone descriptor by ID. */
  getZone(id: string | null): RegisteredDropZone | null {
    if (!id) {
      return null;
    }
    return this.#zones.get(id) ?? null;
  }

  /** Starts a native Tauri drag session and returns a monotonic token for async classification. */
  beginNativeDrag(paths: string[], rawPos: { x: number; y: number }): number {
    this.#dragToken += 1;
    this.isDragging = true;
    this.isBrowserPreviewDrag = false;
    this.dragPaths = paths;
    this.classifiedHover = [];
    this.hoveredZoneId = this.resolveZoneFromPhysicalPosition(rawPos.x, rawPos.y);
    return this.#dragToken;
  }

  /** Applies asynchronous Rust `classify_paths` results if the drag session is still active. */
  applyHoverClassification(token: number, entries: ClassifiedPathEntry[]): void {
    if (!this.isDragging || token !== this.#dragToken) {
      return;
    }
    this.classifiedHover = entries;
  }

  /** Updates the hovered drop zone from a Tauri `PhysicalPosition` during `over` events. */
  updateNativePosition(rawPos: { x: number; y: number }): void {
    if (!this.isDragging) {
      return;
    }
    this.hoveredZoneId = this.resolveZoneFromPhysicalPosition(rawPos.x, rawPos.y);
  }

  /** Starts a browser-preview HTML5 drag session (outside Tauri desktop runtime). */
  beginBrowserDrag(clientPos: { x: number; y: number }): void {
    this.#dragToken += 1;
    this.isDragging = true;
    this.isBrowserPreviewDrag = true;
    this.dragPaths = [];
    this.classifiedHover = [];
    this.hoveredZoneId = this.resolveZoneFromClientPosition(clientPos.x, clientPos.y);
  }

  /** Updates the hovered drop zone from CSS client coordinates during HTML5 `dragover`. */
  updateBrowserPosition(clientPos: { x: number; y: number }): void {
    if (!this.isDragging) {
      return;
    }
    this.hoveredZoneId = this.resolveZoneFromClientPosition(clientPos.x, clientPos.y);
  }

  /** Ends any active drag session and clears hover state. */
  endDrag(): void {
    this.#dragToken += 1;
    this.isDragging = false;
    this.isBrowserPreviewDrag = false;
    this.hoveredZoneId = null;
    this.dragPaths = [];
    this.classifiedHover = [];
  }

  /** Evaluates whether the currently dragged items fit a zone's acceptance policy. */
  evaluateAcceptance(accept: DropZoneAccept): DropHoverVerdict {
    if (!this.isDragging) {
      return "idle";
    }
    if (accept === "any") {
      return "accept";
    }

    const summary = this.hoverSummary;
    if (summary.total === 0) {
      return "accept";
    }

    if (accept === "snapshot") {
      return summary.snapshotCount > 0 ? "accept" : "reject";
    }

    // accept === "scan"
    if (summary.directoryCount > 0 || summary.fileCount > 0 || summary.unknownCount > 0) {
      return "accept";
    }
    if (summary.snapshotCount > 0) {
      return "redirect";
    }
    return "reject";
  }

  /** Maps Tauri physical coordinates to a mounted drop zone ID (with HiDPI fallback). */
  resolveZoneFromPhysicalPosition(rawX: number, rawY: number): string | null {
    if (typeof window === "undefined") {
      return null;
    }
    const scale = window.devicePixelRatio || 1;
    const scaledHit = this.resolveZoneFromClientPosition(rawX / scale, rawY / scale);
    if (scaledHit !== null) {
      return scaledHit;
    }
    // Fallback for compositors/WebViews that already report logical CSS coordinates.
    if (scale !== 1 && rawX <= window.innerWidth && rawY <= window.innerHeight) {
      return this.resolveZoneFromClientPosition(rawX, rawY);
    }
    return null;
  }

  /** Finds the mounted, enabled `<DropZone>` enclosing `(clientX, clientY)` in CSS pixels. */
  resolveZoneFromClientPosition(clientX: number, clientY: number): string | null {
    let matchedId: string | null = null;
    for (const zone of this.#zones.values()) {
      if (zone.disabled?.()) {
        continue;
      }
      const element = zone.getElement();
      if (!element) {
        continue;
      }
      const rect = element.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) {
        continue;
      }
      if (
        clientX >= rect.left &&
        clientX <= rect.right &&
        clientY >= rect.top &&
        clientY <= rect.bottom
      ) {
        matchedId = zone.id;
      }
    }
    return matchedId;
  }
}
