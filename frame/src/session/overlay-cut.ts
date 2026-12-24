import type { OverlayCut } from "$shared/ipc/bindings";

/** What chrome paints nothing on: where a live page shows, only these lie
 *  under a surface. */
const GROUND = "html, body, #root, .shell, .body-row, .stage-column";

/** Where the window wears a material and only the page lies under a panel or
 *  menu, it is drawn see-through, and native cuts the page away under it so
 *  the material shows. Over anything chrome draws itself, under the flat look,
 *  forced colours or reduced transparency it stays solid and the page whole. */
export function overlayCut(surface: HTMLElement): Exclude<OverlayCut, "closed"> {
  const through = wearsMaterial() && alone(surface) && overBareGround(surface);
  surface.toggleAttribute?.("data-through", through);
  return through ? "see_through" : "solid";
}

/** A surface raised beside others must not be read through, whichever came
 *  first: whatever already shows the material turns solid. */
export function solidBeneath(surface: HTMLElement) {
  for (const other of globalThis.document?.querySelectorAll?.("[data-through]") ?? [])
    if (other !== surface) other.removeAttribute("data-through");
}

/** No other surface lies anywhere under or over this one. */
function alone(surface: HTMLElement) {
  const box = surface.getBoundingClientRect();
  return [...document.querySelectorAll("[data-surface]")].every((other) => {
    if (surface.contains(other) || other.contains(surface)) return true;
    const at = other.getBoundingClientRect();
    const apart =
      at.right <= box.left || at.left >= box.right || at.bottom <= box.top || at.top >= box.bottom;
    return at.width === 0 || at.height === 0 || apart;
  });
}

function wearsMaterial() {
  const material = globalThis.document?.documentElement.dataset.material;
  if (!material || material === "none") return false;
  const plain = "(forced-colors: active), (prefers-reduced-transparency: reduce)";
  return !globalThis.matchMedia?.(plain).matches;
}

/** Looks under nine points of the surface, in from its rounded edge. */
function overBareGround(surface: HTMLElement) {
  const box = surface.getBoundingClientRect();
  const inset = 12;
  const xs = [box.left + inset, box.left + box.width / 2, box.right - inset];
  const ys = [box.top + inset, box.top + box.height / 2, box.bottom - inset];
  return xs.every((x) =>
    ys.every((y) => {
      const under = document.elementsFromPoint(x, y).find((element) => !surface.contains(element));
      return !under || under.matches(GROUND);
    }),
  );
}
