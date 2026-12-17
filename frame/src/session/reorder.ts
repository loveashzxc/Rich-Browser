import { duration, easing } from "$shared/lib/motion";

/**
 * Reordering a list in place. The rows it passes slide aside to open a slot
 * for the row being dragged, which waits in that slot as a placeholder while
 * a card of it follows the pointer; all by transform, so the list never lays
 * itself out while a finger is down. Nothing is committed
 * until the drop; then the transforms are held until the reordered list
 * arrives and hands its rows to the list's own motion, which lands each one
 * from wherever it is drawn.
 *
 * The axis is the list's own: rows travel down a column, tabs across the
 * top strip. Rows across may carry their own widths, so a passed row gives
 * way by the dragged row's size, not by a shared step.
 */

const KEY = "data-motion-key";

type Slot = { element: HTMLElement; rect: DOMRect };
export type ReorderAxis = "x" | "y";

const startOf = (rect: DOMRect, axis: ReorderAxis) => (axis === "x" ? rect.left : rect.top);
const crossStartOf = (rect: DOMRect, axis: ReorderAxis) => (axis === "x" ? rect.top : rect.left);
const sizeOf = (rect: DOMRect, axis: ReorderAxis) => (axis === "x" ? rect.width : rect.height);
const crossEndOf = (rect: DOMRect, axis: ReorderAxis) => (axis === "x" ? rect.bottom : rect.right);

export class Reorder {
  #slots: Slot[];
  #from: number;
  #index: number;
  #start: number;
  #axis: ReorderAxis;
  #reach: number;
  #inside = false;

  private constructor(
    slots: Slot[],
    from: number,
    start: number,
    axis: ReorderAxis,
    reach: number,
  ) {
    this.#slots = slots;
    this.#from = from;
    this.#index = from;
    this.#start = start;
    this.#axis = axis;
    this.#reach = reach;
  }

  /** Starts a reorder of the direct row `key` in `list`, or declines when
   *  the row is not one the list can reorder by itself. `pointer` is the
   *  press's coordinate along the list's axis. */
  static begin(
    list: HTMLElement | undefined,
    key: string,
    pointer: number,
    region?: HTMLElement,
    axis: ReorderAxis = "y",
  ): Reorder | null {
    if (!list) return null;
    const slots = [...list.querySelectorAll<HTMLElement>(`:scope > [${KEY}]`)]
      .filter((element) => element.getClientRects().length > 0)
      .map((element) => ({ element, rect: element.getBoundingClientRect() }));
    const from = slots.findIndex((slot) => slot.element.getAttribute(KEY) === key);
    if (from < 0 || slots.length < 2) return null;
    const motion = `transform ${duration("base")}ms ${easing("emphasized")}`;
    // The dragged row steps from slot to slot with the rest; only its dimming
    // eases in.
    const lift = ["opacity"]
      .map((property) => `${property} ${duration("fast")}ms ${easing("out")}`)
      .join(", ");
    for (const [index, slot] of slots.entries()) {
      slot.element.style.transition = index === from ? `${lift}, ${motion}` : motion;
    }
    const dragged = slots[from]!.element;
    dragged.dataset.lifted = "";
    // Past the last row the list's own space still means the end of it.
    const last = slots.at(-1)!.rect;
    const regionRect = region?.getBoundingClientRect();
    const reach = Math.max(
      startOf(last, axis) + sizeOf(last, axis),
      regionRect ? startOf(regionRect, axis) + sizeOf(regionRect, axis) : 0,
    );
    return new Reorder(slots, from, pointer, axis, reach);
  }

  /** Follows the pointer. Returns whether it is over the list, where a drop
   *  reorders; elsewhere the list rests and the drop means something else. */
  update(x: number, y: number): boolean {
    const axis = this.#axis;
    const pointer = axis === "x" ? x : y;
    const cross = axis === "x" ? y : x;
    const first = this.#slots[0]!.rect;
    const last = this.#slots.at(-1)!.rect;
    const dragged = this.#slots[this.#from]!;
    const draggedSize = sizeOf(dragged.rect, axis);
    const inside =
      cross >= crossStartOf(first, axis) - 12 &&
      cross <= crossEndOf(first, axis) + 12 &&
      pointer >= startOf(first, axis) - draggedSize / 2 &&
      pointer <= Math.max(startOf(last, axis) + sizeOf(last, axis) + draggedSize / 2, this.#reach);
    if (!inside) {
      if (this.#inside) this.#rest();
      this.#inside = false;
      return false;
    }
    this.#inside = true;
    dragged.element.dataset.lifted = "";

    // Where the row would land if let go decides the slot; the row itself
    // waits there, at that slot's own start (rows across need not match its
    // width), and every row it passes gives way by the dragged row's size.
    const travel = Math.max(
      startOf(first, axis) - startOf(dragged.rect, axis),
      Math.min(startOf(last, axis) - startOf(dragged.rect, axis), pointer - this.#start),
    );
    const centre = startOf(dragged.rect, axis) + draggedSize / 2 + travel;
    let index = 0;
    for (const [at, slot] of this.#slots.entries()) {
      if (at === this.#from) continue;
      // A tie counts as passed: travel stops with the row's centre on the
      // last row's, and the end of the list must still be reachable.
      if (startOf(slot.rect, axis) + sizeOf(slot.rect, axis) / 2 <= centre) index += 1;
    }
    const shift = (px: number) => `translate${axis === "x" ? "X" : "Y"}(${px}px)`;
    const toSlot = startOf(this.#slots[index]!.rect, axis) - startOf(dragged.rect, axis);
    dragged.element.style.transform = index === this.#from ? "" : shift(toSlot);
    this.#index = index;
    for (const [at, slot] of this.#slots.entries()) {
      if (at === this.#from) continue;
      const move =
        at > this.#from && at <= index
          ? -draggedSize
          : at < this.#from && at >= index
            ? draggedSize
            : 0;
      slot.element.style.transform = move === 0 ? "" : shift(move);
    }
    return true;
  }

  /** The slot the dragged row would take. */
  get slot() {
    return this.#index;
  }

  /** Where the drop lands: whether anything moved, and the tab it goes before. */
  originalRowAt(x: number, y: number): Slot | null {
    return (
      this.#slots.find(
        ({ rect }) => x >= rect.left && x <= rect.right && y >= rect.top && y <= rect.bottom,
      ) ?? null
    );
  }

  target(): { changed: boolean; before: string | null } {
    if (!this.#inside || this.#index === this.#from) return { changed: false, before: null };
    // The first tab at or after the slot: a folder has no tab of its own to
    // stand before, so the drop lands before the next row that does.
    const others = this.#slots.filter((_, at) => at !== this.#from).slice(this.#index);
    for (const { element } of others) {
      const tab = element.dataset.zephiumTabId
        ? element
        : element.querySelector<HTMLElement>("[data-zephium-tab-id]");
      if (tab?.dataset.zephiumTabId) return { changed: true, before: tab.dataset.zephiumTabId };
    }
    return { changed: true, before: null };
  }

  /** No reorder after all: everything slides back to where it was. */
  release() {
    const dragged = this.#slots[this.#from]!.element;
    dragged.style.transition = `transform ${duration("base")}ms ${easing("emphasized")}`;
    this.#rest();
    const done = () => this.clear();
    setTimeout(done, duration("base"));
  }

  /** The reordered list has arrived: drop the transforms without animating,
   *  after its motion has measured where every row was drawn. */
  clear() {
    for (const { element } of this.#slots) {
      element.style.transition = "none";
      element.style.transform = "";
      delete element.dataset.lifted;
    }
    requestAnimationFrame(() => {
      for (const { element } of this.#slots) element.style.transition = "";
    });
  }

  #rest() {
    for (const { element } of this.#slots) element.style.transform = "";
    delete this.#slots[this.#from]!.element.dataset.lifted;
  }
}
