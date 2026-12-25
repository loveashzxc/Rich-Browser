import type { OverlayCut } from "$shared/ipc/bindings";

/** What chrome paints nothing on: where a live page shows, only these lie
 *  under a surface. */
const GROUND = "html, body, #root, .shell, .body-row, .stage-column";

/** Where the window wears a material, native cuts the page away under every
 *  panel and menu ("see_through"): the region has the page beneath chrome show
 *  through a wash unblurred, and cut away it leaves the surface as it looks on
 *  the new tab. Under the flat look, forced colours or reduced transparency
 *  surfaces are opaque and the page stays whole.
 *
 *  The surface is drawn see-through itself only when nothing chrome paints
 *  lies under it. */
export function overlayCut(surface: HTMLElement): Exclude<OverlayCut, "closed"> {
  const material = wearsMaterial();
  surface.toggleAttribute?.("data-through", material && alone(surface) && overBareGround(surface));
  return material ? "see_through" : "solid";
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
    // A card waiting unseen under this one is not drawn over the page.
    if (other.closest?.("[data-covered]")) return true;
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
  // An open menu leaves the body taking no pointer, which would hide all of
  // chrome from the hit test and read every menu as over bare ground.
  const style = document.body?.style;
  const taken = style?.pointerEvents ?? "";
  if (style) style.pointerEvents = "auto";
  const bare = xs.every((x) =>
    ys.every((y) => {
      const under = document
        .elementsFromPoint(x, y)
        // A menu's own frame paints nothing.
        .find((element) => !surface.contains(element) && !element.matches(".ui-menu-point"));
      return !under || under.matches(GROUND);
    }),
  );
  if (style) style.pointerEvents = taken;
  return bare;
}
