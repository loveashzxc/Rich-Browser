import { commands } from "$shared/ipc/bindings";
import { overlayCut } from "./overlay-cut";

/** Where native raises chrome over the page for the one menu that is open.
 *  It is cut beside the panel of `session/tab-layout`, whose owner may be what
 *  the menu was opened from and keeps its own place. */

type Cut = ReturnType<typeof overlayCut>;
type Raise = { x: number; y: number; width: number; height: number; cut: Cut };

let holder: object | null = null;
let sent: Raise | null = null;

/** Raises `panel` as it stands now; the menu says again when it has moved. */
export function showMenu(owner: object, panel: HTMLElement) {
  const box = panel.getBoundingClientRect();
  const raise = {
    x: Math.round(box.left),
    y: Math.round(box.top),
    width: Math.round(box.width),
    height: Math.round(box.height),
    cut: overlayCut(panel),
  };
  const { x, y, width, height, cut } = raise;
  if (![x, y, width, height].every(Number.isFinite) || width <= 0 || height <= 0) return;
  holder = owner;
  if (
    sent &&
    sent.x === x &&
    sent.y === y &&
    sent.width === width &&
    sent.height === height &&
    sent.cut === cut
  )
    return;
  sent = raise;
  // A refused raise must not wedge the next one behind a cut native never took.
  void commands.menuOverlaySet(cut, x, y, width, height).catch(() => {
    if (sent === raise) sent = null;
  });
}

/** Lowers the cut again, if this owner still holds it. */
export function hideMenu(owner: object) {
  if (holder !== owner) return;
  holder = null;
  if (!sent) return;
  sent = null;
  void commands.menuOverlaySet("closed", 0, 0, 0, 0).catch(() => {});
}
