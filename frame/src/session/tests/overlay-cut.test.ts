import { afterEach, expect, test, vi } from "vitest";
import { overlayCut } from "../overlay-cut";

afterEach(() => vi.unstubAllGlobals());

const node = (ground: boolean) => ({ matches: () => ground });

/** A surface over `under`, in a window wearing `material`. */
function cut(material: string | undefined, under: ReturnType<typeof node>, plain = false) {
  const inner = node(false);
  vi.stubGlobal("document", {
    documentElement: { dataset: { material } },
    elementsFromPoint: () => [inner, under],
    querySelectorAll: () => [],
  });
  vi.stubGlobal("matchMedia", () => ({ matches: plain }));
  const toggle = vi.fn();
  const surface = {
    getBoundingClientRect: () => ({ left: 0, top: 0, right: 300, bottom: 200 }),
    contains: (element: unknown) => element === inner,
    toggleAttribute: toggle,
  };
  const page = overlayCut(surface as unknown as HTMLElement);
  expect(toggle.mock.lastCall?.[0]).toBe("data-through");
  return [page, toggle.mock.lastCall?.[1] ? "through" : "washed"];
}

test("a surface is see-through only where the window wears a material", () => {
  for (const material of ["mica", "mica_alt", "acrylic"])
    expect(cut(material, node(true))).toEqual(["see_through", "through"]);
  for (const material of ["none", undefined])
    expect(cut(material, node(true))).toEqual(["solid", "washed"]);
  // Forced colours or reduced transparency: the page stays whole.
  expect(cut("mica", node(true), true)).toEqual(["solid", "washed"]);
});

test("over anything chrome draws it is washed, the page still cut away", () => {
  // The new tab, settings, a panel under a menu: their text would show. A
  // page window beneath would show through the wash unblurred, so it goes.
  expect(cut("acrylic", node(false))).toEqual(["see_through", "washed"]);
});
