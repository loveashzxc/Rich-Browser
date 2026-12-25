import { tabs } from "$domain/tabs";
import * as tabDrag from "./tab-drag.svelte";
import { haptic } from "$shared/lib/haptic";
import { Reorder, type ReorderAxis } from "./reorder";
import type { Away } from "./tab-away";

/** Where a drag is this window's own to handle: its lists of tabs. */
export const OWN_LISTS = ".browser-sidebar, .tab-strip, [data-essentials-drop], [data-tabs-drop]";

/** The hit-tested pointer during a tab drag. */
export type RowDropPoint = {
  id: string;
  x: number;
  y: number;
  /** The element under the pointer, resolved before anything moved. */
  over: Element | null;
  /** Stable row under the pointer before any reorder transforms. */
  originalRow: { element: HTMLElement; rect: DOMRect } | null;
};

/** Where a drag was let go, for the list to decide what that means. */
export type RowDrop = RowDropPoint & {
  /** The tab under the pointer, which a placement goes before. */
  before: string | null;
  /** Whether native may read the point as the page: never over a sidebar
   *  that floats above it. */
  page: boolean;
};

/** A folder carried as one card. */
export type Folder = { name: string; tabs: number };

type Options = {
  /** The list whose direct rows reorder in place. */
  list: () => HTMLElement | undefined;
  /** Whether this list reorders in place, and whether its rows are kept. */
  reorder: (id: string) => { essential: boolean } | null;
  /** The region the list scrolls in, whose room past the last row is the end of it. */
  region?: () => HTMLElement | undefined;
  /** The list's own axis: down a column, or across the top strip. */
  axis?: () => ReorderAxis;
  /** A semantic centre drop may take priority over edge-based reordering. */
  specialDrop?: (drop: RowDrop) => boolean;
  /** The element that would accept a semantic drop at the current pointer. */
  dropTarget?: (point: RowDropPoint) => HTMLElement | null;
  /** Given where what is dragged is a folder. */
  folder?: () => Folder;
  /** A drop anywhere but back into the list's own order. */
  drop: (drop: RowDrop) => void;
};

/** The tab a drop goes before: the one under the pointer, or the one after it
 *  when the pointer is past its middle, so the end of a row or a list can be
 *  chosen by dropping on the last tab's far half. */
export function placeBefore(
  over: Element | null,
  x: number,
  y: number,
  dragged: string,
  axis: ReorderAxis = "y",
): string | null {
  const row = over?.closest<HTMLElement>("[data-zephium-tab-id]");
  if (!row) return null;
  const rect = row.getBoundingClientRect();
  // Kept sites and pinned tiles stand side by side, whatever the list's axis.
  const sideways = axis === "x" || !!over?.closest("[data-essentials-drop], [data-tile-row]");
  const after = sideways ? x > rect.left + rect.width / 2 : y > rect.top + rect.height / 2;
  if (!after && row.dataset.zephiumTabId !== dragged) return row.dataset.zephiumTabId ?? null;
  const rows = [
    ...(row.closest("ul")?.querySelectorAll<HTMLElement>("[data-zephium-tab-id]") ?? []),
  ];
  const next = rows
    .slice(rows.indexOf(row) + 1)
    .find((candidate) => candidate.dataset.zephiumTabId !== dragged);
  return next?.dataset.zephiumTabId ?? null;
}

/**
 * One drag gesture for every list of tabs: the sidebar's rows, the rail, the
 * kept sites. A press becomes a drag only past a small movement, so a click
 * stays a click; the pointer is captured and followed once per frame by a
 * card of the tab, whatever the list is. Over the list's own rows the row
 * itself waits in the slot a drop would take (see reorder.ts). Letting go
 * inside the list reorders it; letting go anywhere else is the list's to
 * interpret.
 */
export class RowDrag {
  /** The card that follows the pointer, wherever it is and whatever the list does with the row. */
  ghost = $state<{ id: string; x: number; y: number } | null>(null);

  #options: Options;
  #down: { x: number; y: number } | null = null;
  #id = "";
  #pointerId: number | null = null;
  #captured: HTMLElement | null = null;
  #listening = false;
  #dragging = false;
  #pointer = { x: 0, y: 0 };
  #frame = 0;
  #swallow = false;
  #reorder: Reorder | null = null;
  #dropTarget: HTMLElement | null = null;
  // A drop already committed, held where it was drawn until the reordered
  // list arrives.
  #landing: Reorder | null = null;
  #essential = false;
  #axis: ReorderAxis = "y";
  #bounds: DOMRect | null = null;
  #floating = false;
  #native = false;
  #slot = -1;
  #page = false;
  // The drag as the other windows see it, once native has taken it up.
  #away: Away | null = null;
  #gesture = 0;

  constructor(options: Options) {
    this.#options = options;
  }

  isForeignPointer(pointerId: number): boolean {
    return this.#pointerId !== null && pointerId !== this.#pointerId;
  }

  #onLostCapture = (event: PointerEvent) => {
    if (this.isForeignPointer(event.pointerId)) return;
    this.abandon();
  };

  // A row that leaves the page takes its capture with it, and says so only
  // to the document: a tab closed while it was carried.
  #onCaptureGone = (event: PointerEvent) => {
    if (event.target !== document || this.isForeignPointer(event.pointerId)) return;
    this.abandon();
  };

  #onWindowBlur = () => {
    this.abandon();
  };

  #onWindowPointerEnd = (event: PointerEvent) => {
    if (this.isForeignPointer(event.pointerId)) return;
    this.abandon();
  };

  #onContextMenu = () => {
    if (this.#dragging) this.abandon();
  };

  #onKeyDown = (event: KeyboardEvent) => {
    if (!this.#dragging || event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    this.#swallow = true;
    this.abandon();
  };

  #attachWindowListeners() {
    if (this.#listening || typeof window === "undefined") return;
    this.#listening = true;
    document.addEventListener("lostpointercapture", this.#onCaptureGone);
    window.addEventListener("blur", this.#onWindowBlur);
    window.addEventListener("pointerup", this.#onWindowPointerEnd);
    window.addEventListener("pointercancel", this.#onWindowPointerEnd);
    window.addEventListener("contextmenu", this.#onContextMenu, true);
    window.addEventListener("keydown", this.#onKeyDown, true);
  }

  #detachWindowListeners() {
    if (!this.#listening || typeof window === "undefined") return;
    this.#listening = false;
    document.removeEventListener("lostpointercapture", this.#onCaptureGone);
    window.removeEventListener("blur", this.#onWindowBlur);
    window.removeEventListener("pointerup", this.#onWindowPointerEnd);
    window.removeEventListener("pointercancel", this.#onWindowPointerEnd);
    window.removeEventListener("contextmenu", this.#onContextMenu, true);
    window.removeEventListener("keydown", this.#onKeyDown, true);
  }

  down(event: PointerEvent, id: string) {
    if (event.button !== 0) return;
    if (this.isForeignPointer(event.pointerId)) return;
    this.#swallow = false;
    if (this.#dragging || this.#down !== null) this.abandon();
    this.#down = { x: event.clientX, y: event.clientY };
    this.#id = id;
    this.#pointerId = event.pointerId;
    this.#dragging = false;
    this.#attachWindowListeners();
  }

  move(event: PointerEvent) {
    const start = this.#down;
    if (start === null) return;
    if (this.isForeignPointer(event.pointerId)) return;
    if (event.isTrusted && event.pointerType === "mouse" && (event.buttons & 1) === 0) {
      this.abandon();
      return;
    }
    if (
      !this.#dragging &&
      Math.abs(event.clientX - start.x) + Math.abs(event.clientY - start.y) > 4
    ) {
      const target = event.currentTarget;
      if (target instanceof HTMLElement) {
        try {
          target.setPointerCapture(event.pointerId);
          this.#captured = target;
          target.addEventListener("lostpointercapture", this.#onLostCapture);
        } catch {
          // Synthetic pointer events in tests may not map to an active pointer.
        }
      }
      this.#dragging = true;
      tabDrag.begin(this.#id);
      document.body.style.cursor = "grabbing";
      const sidebar = target instanceof Element ? target.closest(".browser-sidebar") : null;
      this.#bounds = sidebar?.getBoundingClientRect() ?? null;
      this.#floating = sidebar?.hasAttribute("data-hidden") ?? false;
      this.#native = false;
      this.#slot = -1;
      this.#page = false;
      const reorder = this.#options.reorder(this.#id);
      this.#essential = reorder?.essential ?? false;
      this.#axis = this.#options.axis?.() ?? "y";
      this.#reorder = reorder
        ? Reorder.begin(
            this.#options.list(),
            `tab:${this.#id}`,
            this.#axis === "x" ? event.clientX : event.clientY,
            this.#options.region?.(),
            this.#axis,
          )
        : null;
      const gesture = ++this.#gesture;
      const id = this.#id;
      const kept = this.#essential;
      void import("./tab-away")
        .then(({ carry }) => carry(id, kept, this.#options.folder?.()))
        .then((away) => {
          if (gesture === this.#gesture && this.#dragging) this.#away = away;
          else away?.cancel();
        })
        // Without native the drag stays in its own window.
        .catch(() => {});
    }
    if (!this.#dragging) return;

    this.#pointer = { x: event.clientX, y: event.clientY };
    if (this.#frame !== 0) return;
    this.#frame = requestAnimationFrame(() => {
      this.#frame = 0;
      const { x, y } = this.#pointer;
      const inPlace = this.#reorder?.update(x, y) ?? false;
      this.#feel(inPlace, x);
      // Past its own lists the card is native's, drawn over every window.
      const own = inPlace || !!document.elementFromPoint(x, y)?.closest(OWN_LISTS);
      const mine = this.#away?.move(own) ?? true;
      this.ghost = mine ? { id: this.#id, x, y } : null;
      tabDrag.hover(x, y);
      if (this.#options.dropTarget) {
        this.#showDropTarget(
          this.#options.dropTarget({
            id: this.#id,
            x,
            y,
            over: document.elementFromPoint(x, y),
            originalRow: this.#reorder?.originalRowAt(x, y) ?? null,
          }),
        );
      }
      // Carried, native previews the split in whichever window is under it.
      if (!this.#away && this.#onPage(x, y)) {
        this.#native = true;
        tabs.dragOver(x, y);
      } else if (this.#native) {
        this.#native = false;
        tabs.dragOver(null, null);
      }
    });
  }

  up(event: PointerEvent) {
    if (event.pointerId !== this.#pointerId) return;
    const over = document.elementFromPoint(event.clientX, event.clientY);
    const before = placeBefore(over, event.clientX, event.clientY, this.#id, this.#axis);
    const dragged = this.#dragging;
    const id = this.#id;
    const reorder = this.#reorder;
    const essential = this.#essential;
    if (reorder && this.#frame !== 0) reorder.update(event.clientX, event.clientY);
    const own = !!over?.closest(OWN_LISTS);
    const away = this.#away;
    this.#away = null;
    const mine = away?.release(own || !!reorder?.target()?.changed) ?? true;
    this.#release(event);
    this.#reset();
    if (!dragged) return;
    this.#swallow = true;
    if (!mine) {
      reorder?.release();
      return;
    }

    const drop: RowDrop = {
      id,
      x: event.clientX,
      y: event.clientY,
      over,
      before,
      originalRow: reorder?.originalRowAt(event.clientX, event.clientY) ?? null,
      // Its own lists are never the page, whatever covers what.
      page: !own && this.#onPage(event.clientX, event.clientY),
    };
    if (this.#options.specialDrop?.(drop)) {
      reorder?.release();
      return;
    }
    const placed = reorder?.target();
    if (reorder && placed?.changed) {
      this.#landing?.clear();
      this.#landing = reorder;
      void tabDrag.move(id, essential, placed.before).then(() => {
        if (this.#landing !== reorder) return;
        // Refused: slide home at once. Accepted: the reordered list is on
        // its way and lands the rows itself; if it never comes, slide home.
        const home = () => {
          if (this.#landing !== reorder) return;
          this.#landing = null;
          reorder.release();
        };
        if (tabDrag.moveFailed()) home();
        else setTimeout(home, 600);
      });
      return;
    }
    reorder?.release();
    this.#options.drop(drop);
  }

  #onPage(x: number, y: number) {
    const bounds = this.#bounds;
    if (!this.#floating || bounds === null) return true;
    return x < bounds.left || x > bounds.right || y < bounds.top || y > bounds.bottom;
  }

  cancel(event: PointerEvent) {
    if (event.pointerId !== this.#pointerId) return;
    this.#release(event);
    this.#reorder?.release();
    this.#reset();
  }

  /** Abandons any drag in progress, as a context menu opening does. */
  abandon() {
    this.#reorder?.release();
    this.#reset();
  }

  /** Whether a click is the end of a drag, and so not a click at all. */
  swallowClick(): boolean {
    const swallow = this.#swallow;
    this.#swallow = false;
    return swallow;
  }

  /** The list has changed shape: a held drop has arrived. Call after the
   *  list's own motion has measured where every row was drawn. */
  landed() {
    this.#landing?.clear();
    this.#landing = null;
  }

  /** A tick as the row snaps into a new slot, and a firmer one on reaching the page. */
  #feel(inPlace: boolean, x: number) {
    const slot = this.#reorder?.slot ?? -1;
    if (inPlace && slot !== this.#slot) {
      if (this.#slot !== -1) haptic("align");
      this.#slot = slot;
    } else if (!inPlace) this.#slot = -1;
    const page = !inPlace && this.#bounds !== null && x > this.#bounds.right;
    if (page && !this.#page) haptic("level");
    this.#page = page;
  }

  #releaseCapture(pointerId = this.#pointerId) {
    const target = this.#captured;
    if (!target) return;
    this.#captured = null;
    target.removeEventListener("lostpointercapture", this.#onLostCapture);
    if (pointerId !== null && target.hasPointerCapture(pointerId)) {
      try {
        target.releasePointerCapture(pointerId);
      } catch {
        // Ignore if capture was already released.
      }
    }
  }

  #release(event: PointerEvent) {
    this.#releaseCapture(event.pointerId);
    const target = event.currentTarget;
    if (target instanceof HTMLElement && target.hasPointerCapture(event.pointerId)) {
      try {
        target.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore if capture was already released.
      }
    }
  }

  #showDropTarget(target: HTMLElement | null) {
    if (target === this.#dropTarget) return;
    this.#dropTarget?.removeAttribute("data-tab-drop-target");
    this.#dropTarget = target;
    target?.setAttribute("data-tab-drop-target", "");
  }

  #reset() {
    this.#showDropTarget(null);
    const wasDragging = this.#dragging;
    this.#detachWindowListeners();
    this.#releaseCapture();
    if (this.#frame !== 0) {
      cancelAnimationFrame(this.#frame);
      this.#frame = 0;
    }
    this.#down = null;
    this.#id = "";
    this.#pointerId = null;
    this.#dragging = false;
    this.#reorder = null;
    this.ghost = null;
    this.#away?.cancel();
    this.#away = null;
    if (wasDragging) {
      document.body.style.cursor = "";
      tabDrag.end();
    }
  }
}
