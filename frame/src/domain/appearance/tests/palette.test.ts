import { describe, expect, it } from "vitest";
import {
  chosenAccent,
  contrastOf,
  decodeShare,
  encodeShare,
  onAccent,
  parseTheme,
  preset,
  presets,
  resolveTheme,
  seedVars,
  serializeTheme,
  withAccent,
  withoutKeptAccent,
} from "../palette";

const nord = resolveTheme("nord", "").spec;

it("overrides both modes without rewriting a space or accepting arbitrary CSS", () => {
  const custom = structuredClone(nord);
  const sky = withAccent(custom, "sky");
  expect(sky.light.accent).toBe("#205da9");
  expect(sky.dark.accent).toBe("#88baff");
  expect(sky.dark.bg).toBe(nord.dark.bg);
  expect(withAccent(custom, "auto")).toEqual(nord);
  expect(withAccent(custom, "url(evil)")).toBe(custom);
});

describe("the accent", () => {
  const light = (hex: string) => {
    const [r, g, b] = [1, 3, 5].map((at) => {
      const c = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  };
  const ratio = (a: string, b: string) => {
    const [low, high] = [light(a), light(b)].sort((x, y) => x - y);
    return (high! + 0.05) / (low! + 0.05);
  };
  const zephium = resolveTheme("zephium", "").spec;

  it("keeps a colour of one's own as chosen and serves both modes with it", () => {
    expect(chosenAccent(nord, "#0000ff")).toEqual({
      id: "own",
      light: "#0000ff",
      dark: "#0000ff",
    });
    expect(chosenAccent(nord, "sky").id).toBe("sky");
    expect(chosenAccent(nord, "auto")).toMatchObject({ id: "auto", dark: nord.dark.accent });
  });

  it("shows a colour once set in the theme's own colours as one's own", () => {
    const edited = { ...nord, dark: { ...nord.dark, accent: "#00ff00" } };
    expect(chosenAccent(edited)).toEqual({ id: "own", light: "#00ff00", dark: "#00ff00" });
    expect(withAccent(edited).light.accent).toBe("#00ff00");
    expect(chosenAccent(edited, "sky").id).toBe("sky");
    expect(withoutKeptAccent(edited)).toEqual(nord);
    expect(withoutKeptAccent(nord)).toBe(nord);
  });

  it.each(["#0000ff", "#1e6bff", "#ffff00", "#ff0000", "#88baff", "#ff9e7c", "#808080"])(
    "%s can be seen and read in both modes",
    (hex) => {
      const vars = seedVars(withAccent(zephium, hex), 50);
      for (const [mode, grounds] of [
        ["dark", ["#1e1e22", "#46464a"]],
        ["light", ["#f7f6f4", "#edece9"]],
      ] as const)
        for (const ground of grounds) {
          expect(ratio(vars[`--seed-${mode}-accent`]!, ground)).toBeGreaterThanOrEqual(3);
          expect(ratio(vars[`--seed-${mode}-accent-text`]!, ground)).toBeGreaterThanOrEqual(4.5);
        }
    },
  );

  it("leaves a colour that is already clear exactly as it is", () => {
    const vars = seedVars(zephium, 50);
    expect(vars["--seed-dark-accent"]).toBe("#ff9e7c");
    expect(vars["--seed-dark-accent-text"]).toBe("#ff9e7c");
    expect(vars["--seed-light-accent-text"]).toBe("#a94229");
  });
});

describe("theme storage", () => {
  it("names every preset once, Zephium first", () => {
    expect(presets[0]!.id).toBe("zephium");
    expect(new Set(presets.map((entry) => entry.id)).size).toBe(presets.length);
  });

  it("round-trips a custom theme and refuses anything core would refuse", () => {
    expect(parseTheme(serializeTheme(nord))).toEqual(nord);
    const text = serializeTheme(nord);
    for (const invalid of [
      text.replace("#eceff4", "#ECEFF4"),
      text.replace("#eceff4", "#eceff"),
      text.replace(/}$/, ',"contrast":50}'),
      text.replace('"from":"nord"', '"from":"custom"'),
      text.replace("}", ',"css":"x"}'),
      "[]",
      "",
      text + " ".repeat(400),
    ])
      expect(parseTheme(invalid)).toBeNull();
  });

  it("resolves a broken or unknown choice to Zephium", () => {
    expect(resolveTheme("custom", "{").id).toBe("zephium");
    expect(resolveTheme("monokai", "").id).toBe("zephium");
    expect(resolveTheme("custom", serializeTheme(nord))).toMatchObject({ custom: true });
  });

  it("shares a theme as one pasteable string", () => {
    const shared = encodeShare({ spec: nord, contrast: 64 });
    expect(shared).toMatch(/^zephium-theme:v1:[A-Za-z0-9_-]+$/);
    expect(decodeShare(`  ${shared}\n`)).toEqual({ spec: nord, contrast: 64 });
    const share = (body: string) => `zephium-theme:v1:${btoa(body)}`;
    expect(decodeShare(share(serializeTheme(nord)))).toBeNull();
    for (const contrast of ["101", "6.5", '"50"'])
      expect(
        decodeShare(share(serializeTheme(nord).replace(/}$/, `,"contrast":${contrast}}`))),
      ).toBeNull();
    for (const invalid of ["", "zephium-theme:v1:", "zephium-theme:v2:abc", shared + "!"])
      expect(decodeShare(invalid)).toBeNull();
    expect(decodeShare(`zephium-theme:v1:${btoa('{"light":1}')}`)).toBeNull();
  });

  it("reads a stored contrast strictly", () => {
    expect(contrastOf("0")).toBe(0);
    expect(contrastOf("100")).toBe(100);
    for (const text of ["", "101", "050", "5.5", "-1"]) expect(contrastOf(text)).toBe(50);
  });

  it("sets ink on an accent that reads against it", () => {
    expect(onAccent("#0969da")).toBe("#ffffff");
    expect(onAccent(preset("nord")!.dark.accent)).not.toBe("#ffffff");
  });
});
