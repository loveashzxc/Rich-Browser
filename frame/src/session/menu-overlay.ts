import { commands } from "$shared/ipc/bindings";

/** Where native raises chrome over the page for the one menu that is open.
 *  It is cut beside the panel of `session/tab-layout`, whose owner may be what
 *  the menu was opened from and keeps its own place. */

type Cut = { x: number; y: number; width: number; height: number };

let holder: object | null = null;
let sent: Cut | null = null;

/** Raises `panel` as it stands now; the menu says again when it has moved. */
export function showMenu(owner: object, panel: HTMLElement) {
  const box = panel.getBoundingClientRect();
  const cut = {
    x: Math.round(box.left),
    y: Math.round(box.top),
    width: Math.round(box.width),
    height: Math.round(box.height),
  };
  if (!Object.values(cut).every(Number.isFinite) || cut.width <= 0 || cut.height <= 0) return;
  holder = owner;
  if (
    sent &&
    sent.x === cut.x &&
    sent.y === cut.y &&
    sent.width === cut.width &&
    sent.height === cut.height
  )
    return;
  sent = cut;
  // A refused raise must not wedge the next one behind a cut native never took.
  void commands.menuOverlaySet(true, cut.x, cut.y, cut.width, cut.height).catch(() => {
    if (sent === cut) sent = null;
  });
}

/** Lowers the cut again, if this owner still holds it. */
export function hideMenu(owner: object) {
  if (holder !== owner) return;
  holder = null;
  if (!sent) return;
  sent = null;
  void commands.menuOverlaySet(false, 0, 0, 0, 0).catch(() => {});
}
