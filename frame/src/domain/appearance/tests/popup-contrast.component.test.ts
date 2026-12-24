import "$styles/global.css";
import { afterEach, expect, test } from "vitest";
import { cdp } from "vitest/browser";
import { presets } from "../palette";
import * as theme from "../theme";

type Rgb = [number, number, number];
type Rgba = [...Rgb, number];

const look = {
  custom: "",
  level: "50",
  contrast: false,
  font: "system",
  fontSize: "13",
  codeFont: "system",
};
const materials = ["acrylic", "mica", "mica_alt"];
// The Studio colour mixes at most 60 / 8 percent into a floating surface.
const studio = ["", "#ff0000", "#00ff00", "#0000ff", "#000000", "#ffffff"];
const root = document.documentElement;
// Windows keeps its materials near the theme: light ones take most of their
// lightness from their own tint, dark ones can read as a grey haze.
// With transparency effects off Windows paints its own solid theme colour
// instead, which lies inside these bounds.
const worstMaterial: Record<"light" | "dark", Rgb> = {
  light: [192, 192, 192],
  dark: [128, 128, 128],
};

function parse(color: string): Rgba {
  const context = document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
  context.fillStyle = color;
  context.fillRect(0, 0, 1, 1);
  const [r, g, b, a] = context.getImageData(0, 0, 1, 1).data;
  return [r!, g!, b!, a! / 255];
}

function rgba(token: string): Rgba {
  const probe = document.createElement("div");
  probe.style.color = `var(${token})`;
  document.body.append(probe);
  const color = parse(getComputedStyle(probe).color);
  probe.remove();
  return color;
}

/** A surface as chrome paints it: over its own content, or see-through with
 *  only the page under it. */
function surface(through: boolean): Rgba {
  const sheet = document.createElement("style");
  // As weak as a component's own rule, so the material's rule wins over it.
  sheet.textContent = ".popup-probe { background: var(--color-menu); }";
  const probe = document.createElement("div");
  probe.className = "popup-probe";
  probe.toggleAttribute("data-surface", true);
  probe.toggleAttribute("data-through", through);
  document.head.append(sheet);
  document.body.append(probe);
  const color = parse(getComputedStyle(probe).backgroundColor);
  probe.remove();
  sheet.remove();
  return color;
}

/** What the window itself lays between the material and a floating surface. */
function ground(): Rgba[] {
  const shell = document.createElement("div");
  shell.className = "shell";
  document.body.append(shell);
  const layers = [document.body, shell].map((node) =>
    parse(getComputedStyle(node).backgroundColor),
  );
  shell.remove();
  return layers;
}

const over = ([r, g, b, a]: Rgba, under: Rgb): Rgb =>
  [r, g, b].map((channel, at) => channel * a + under[at]! * (1 - a)) as Rgb;

function luminance(color: Rgb) {
  const [r, g, b] = color.map((channel) => {
    const value = channel / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  }) as Rgb;
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function ratio(a: Rgb, b: Rgb) {
  const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (high! + 0.05) / (low! + 0.05);
}

afterEach(() => {
  theme.applyCustomization({ ...look, theme: "zephium" });
  root.style.removeProperty("--folio-tint");
  root.style.removeProperty("--folio-share");
  delete root.dataset.material;
});

// A floating surface lies over the window's ground on the system material,
// taken here at its worst. The default theme
// keeps 4.5:1. A palette whose own quiet text is near or under that on a solid
// surface may lose no more than a fifth of it.
test("floating surfaces stay readable on every Windows material", () => {
  const failures: string[] = [];
  for (const entry of presets) {
    theme.applyCustomization({ ...look, theme: entry.id });
    for (const mode of ["light", "dark"] as const) {
      root.dataset.theme = mode;
      for (const material of materials) {
        root.dataset.material = material;
        for (const tint of studio) {
          root.style.setProperty("--folio-tint", tint || "transparent");
          root.style.setProperty("--folio-share", tint ? "7.5%" : "0%");
          const solid = rgba("--color-float").slice(0, 3) as Rgb;
          for (const through of [false, true]) {
            const fill = surface(through);
            // Without the see-through share there is nothing left to test.
            expect(fill[3]).toBeLessThan(0.8);
            const under = [...ground(), fill].reduce(
              (below, layer) => over(layer, below),
              worstMaterial[mode],
            );
            for (const token of ["--color-text", "--color-muted"]) {
              const ink = rgba(token);
              const best = ratio(over(ink, solid), solid);
              const floor = entry.id === "zephium" ? 4.5 : Math.min(4.5, best * 0.8);
              const got = ratio(over(ink, under), under);
              if (got < floor)
                failures.push(
                  `${entry.id} ${mode} ${material} ${tint || "no tint"} ${through ? "through" : "solid"} ${token} ${got.toFixed(2)} of ${best.toFixed(2)}`,
                );
            }
          }
        }
      }
    }
  }
  expect(failures).toEqual([]);
});

test("the light fill is for a see-through surface only", () => {
  theme.applyCustomization({ ...look, theme: "zephium" });
  root.dataset.material = "acrylic";
  root.dataset.theme = "dark";
  expect(surface(true)[3]).toBeLessThan(surface(false)[3]);
});

test("refusing transparency turns an open see-through surface solid at once", async () => {
  theme.applyCustomization({ ...look, theme: "zephium" });
  root.dataset.material = "acrylic";
  root.dataset.theme = "dark";
  const emulate = (features: { name: string; value: string }[]) =>
    (cdp() as unknown as { send(method: string, params: object): Promise<unknown> }).send(
      "Emulation.setEmulatedMedia",
      { features },
    );
  expect(surface(true)[3]).toBeLessThan(0.2);
  for (const feature of [
    { name: "prefers-reduced-transparency", value: "reduce" },
    { name: "forced-colors", value: "active" },
  ]) {
    await emulate([feature]);
    try {
      expect(surface(true)[3]).toBe(1);
    } finally {
      await emulate([]);
    }
  }
});

test("without a material a floating surface is solid", () => {
  theme.applyCustomization({ ...look, theme: "zephium" });
  root.dataset.material = "none";
  expect(rgba("--color-menu")[3]).toBe(1);
  expect(surface(true)[3]).toBe(1);
});
