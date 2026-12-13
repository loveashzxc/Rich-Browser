import { describe, expect, it } from "vitest";
import { brandWash, tintBrand } from "../lib/tint-brand";

describe("tintBrand without colours lands on the approved defaults", () => {
  it("light: letter, caption and control are the Folio base values", () => {
    const tint = tintBrand({ light: true, upper: true, colors: [], points: [], strength: 36 });
    expect(tint.letter).toBe("rgb(214 213 211)");
    expect(tint.caption).toBe("rgb(196 195 193)");
    expect(tint.control).toBe("rgb(54 52 55)");
    expect(tint.brand).toBe("rgb(247 246 244)");
    expect(tint.wash).toBe("none");
  });

  it("dark: letter, caption and control step up from the dark base", () => {
    const tint = tintBrand({ light: false, upper: true, colors: [], points: [], strength: 36 });
    expect(tint.letter).toBe("rgb(63 63 67)");
    expect(tint.caption).toBe("rgb(81 81 85)");
    expect(tint.control).toBe("rgb(219 219 224)");
    expect(tint.brand).toBe("rgb(30 30 34)");
  });
});

describe("tintBrand with one colour point", () => {
  // Hand-computed from the approved formula: light, upper, #4fa1c9 at
  // [14, 24], strength 36 (amount .6, weight ~.405).
  const tint = tintBrand({
    light: true,
    upper: true,
    colors: ["#4fa1c9"],
    points: [[14, 24]],
    strength: 36,
  });

  it("moves the brand toward the colour by the strength", () => {
    expect(tint.brand).toBe("rgb(146 195 218)");
  });

  it("steps letter and caption from the tinted ground", () => {
    expect(tint.letter).toBe("rgb(150 181 195)");
    expect(tint.caption).toBe("rgb(132 163 177)");
  });

  it("mixes the control mark partway to the hue", () => {
    expect(tint.control).toBe("rgb(61 82 95)");
  });

  it("paints one radial field per point, in order", () => {
    expect(tint.wash).toBe("radial-gradient(ellipse 66% 105% at 14% 24%, #4fa1c9, transparent)");
    expect(brandWash([], [])).toBe("none");
  });

  it("centred field measures distance from the centred mark", () => {
    const centred = tintBrand({
      light: true,
      upper: false,
      colors: ["#4fa1c9"],
      points: [[14, 24]],
      strength: 36,
    });
    expect(centred.letter).not.toBe(tint.letter);
  });
});
