import type { PageArea } from "$shared/ipc/bindings";

const GAP = 8;
const NARROWEST = 300;
const WIDEST = 420;

export type Place = {
  left: number;
  width: number;
  /** From the window's top, or from its bottom when it stands over the field. */
  edge: number;
  above: boolean;
  /** The most it may take without leaving the page. */
  room: number;
};

/** Where a window of `tall` pixels hangs at a field, always inside the page.
 *  `null` when the page has no room for one. */
export function placeAt(
  field: PageArea,
  page: PageArea,
  tall: number,
  windowHeight: number,
): Place | null {
  const start = page.x + GAP;
  const end = page.x + page.width - GAP;
  const width = Math.min(Math.max(field.width, NARROWEST), WIDEST, end - start);
  const below = page.y + page.height - GAP - (field.y + field.height + GAP);
  const over = field.y - GAP - (page.y + GAP);
  const above = below < tall && over > below;
  const room = Math.min(above ? over : below, page.height - 2 * GAP);
  if (width < 200 || room < 110) return null;
  return {
    left: Math.max(start, Math.min(field.x, end - width)),
    width,
    edge: above ? windowHeight - field.y + GAP : field.y + field.height + GAP,
    above,
    room,
  };
}
