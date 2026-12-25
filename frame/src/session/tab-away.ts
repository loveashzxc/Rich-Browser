// A tab carried out of its window's lists, seen from both ends. Native reads the
// cursor, draws the card there and decides where the tab lands; this only says
// whether the pointer is still over its own lists, and, in the window it is
// carried over, where in the list it would stand. Loaded on the first drag.
import { commands, type DragCard } from "$shared/ipc/bindings";
import { tabs } from "$domain/tabs";
import { favicons } from "$domain/favicons";
import * as m from "$shared/i18n/messages";
import { OWN_LISTS, placeBefore, type Folder } from "./row-drag.svelte";

export type Away = {
  /** The pointer moved. Answers whether the drag is still this window's own. */
  move(own: boolean): boolean;
  /** Let go. Answers whether this window still places the tab itself. */
  release(own: boolean): boolean;
  cancel(): void;
};

// The lists themselves: the strip's scroller around one carries the same mark.
const TODAY = '.strip-tabs, ul[data-folder-drop-section="today"]';

/** The theme's colours as the bytes a native card can paint. */
function colours() {
  const host = document.querySelector(".shell") ?? document.body;
  const context = document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  if (!context) return null;
  const probe = host.appendChild(document.createElement("i"));
  // Each name is laid over the ones before it, as the chrome layers them.
  const mixed = (...names: string[]): [number, number, number] => {
    for (const name of names) {
      probe.style.color = `var(--color-${name})`;
      context.fillStyle = getComputedStyle(probe).color;
      context.fillRect(0, 0, 1, 1);
    }
    const [r, g, b] = context.getImageData(0, 0, 1, 1).data;
    return [r!, g!, b!];
  };
  const result = {
    page: mixed("page"),
    panel: mixed("page", "raised"),
    text: mixed("page", "raised", "text"),
    muted: mixed("page", "raised", "muted"),
    line: mixed("page", "raise-active"),
  };
  probe.remove();
  return result;
}

function describe(id: string, folder?: Folder): DragCard | null {
  const tab = tabs.tabs().find((candidate) => candidate.id === id);
  const paint = (tab || folder) && colours();
  if (!paint) return null;
  const image = favicons.image(tab?.icon);
  return {
    title: folder?.name ?? (tab?.url ? tab.title : ""),
    count: folder ? m.drag_tab_count({ count: folder.tabs }) : null,
    icon:
      image && image.width === image.height && image.width <= 64
        ? { side: image.width, rgba: Array.from(image.data) }
        : null,
    ...paint,
  };
}

/** Starts carrying `id`; null where its window keeps its tabs. `kept`: it
 *  stands among the kept sites, so it is never all a window holds. */
export async function carry(id: string, kept: boolean, folder?: Folder): Promise<Away | null> {
  const card = describe(id, folder);
  const lone = card && (await commands.tabDragStart(id, kept, card));
  if (lone === null) return null;
  // A window that left with its only tab follows the pointer, so where the
  // pointer is in it says nothing from then on.
  let left = false;
  const effective = (own: boolean) => {
    left ||= !own;
    return own && !(lone && left);
  };
  // One report at a time; only the newest one waits.
  let next: boolean | null = null;
  let sending: Promise<void> | null = null;
  const send = async () => {
    while (next !== null) {
      const own = next;
      next = null;
      // A report that fails is made good by the next one, or by letting go.
      await commands.tabDragMove(own).catch(() => {});
    }
    sending = null;
  };
  return {
    move(own) {
      next = effective(own);
      const mine = next;
      sending ??= send();
      return mine;
    },
    release(own) {
      const mine = effective(own);
      next = null;
      // Refused, the tab stays where it is.
      void (sending ?? Promise.resolve()).then(() => commands.tabDragRelease(mine)).catch(() => {});
      return mine;
    },
    cancel() {
      next = null;
      void commands.tabDragCancel().catch(() => {});
    },
  };
}

let mark: HTMLElement | null = null;
let said = "";

/** The insertion line, with a dot at its start. */
function draw(row: DOMRect, sideways: boolean, after: boolean) {
  if (!mark) {
    mark = document.body.appendChild(document.createElement("div"));
    mark.dataset.tabDropMark = "";
    mark.setAttribute("aria-hidden", "true");
    mark.style.cssText =
      "position:fixed;z-index:50;pointer-events:none;border-radius:2px;background:var(--color-accent)";
    const dot = mark.appendChild(document.createElement("i"));
    dot.style.cssText =
      "position:absolute;top:-3px;left:-3px;width:8px;height:8px;border-radius:50%;background:inherit";
  }
  const edge = sideways
    ? (after ? row.right + 1 : row.left - 3) + "px"
    : (after ? row.bottom : row.top - 2) + "px";
  mark.style.left = sideways ? edge : `${row.left}px`;
  mark.style.top = sideways ? `${row.top}px` : edge;
  mark.style.width = sideways ? "2px" : `${row.width}px`;
  mark.style.height = sideways ? `${row.height}px` : "2px";
}

function clear() {
  mark?.remove();
  mark = null;
}

/** A tab of another window is over this one at `point`, or has left. */
export function hovered(point: { x: number; y: number; drag: number } | null) {
  if (!point) {
    said = "";
    clear();
    return;
  }
  const over = document.elementFromPoint(point.x, point.y);
  const onList = !!over?.closest(OWN_LISTS);
  const today = document.querySelector<HTMLElement>(TODAY);
  const sideways = !!today?.matches(".strip-tabs");
  const before = over?.closest(TODAY)
    ? placeBefore(over, point.x, point.y, "", sideways ? "x" : "y")
    : null;
  const rows = [...(today?.querySelectorAll<HTMLElement>("[data-zephium-tab-id]") ?? [])];
  const row = before
    ? rows.find((candidate) => candidate.dataset.zephiumTabId === before)
    : rows.at(-1);
  if (onList && row) draw(row.getBoundingClientRect(), sideways, !before);
  else clear();
  const report = `${point.drag} ${onList} ${before}`;
  if (report === said) return;
  said = report;
  void commands.tabDragSpot(point.drag, onList, before).catch(() => {
    said = "";
  });
}
