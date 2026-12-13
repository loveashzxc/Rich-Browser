export type Point = [number, number];
export type Colors = { v: 1; colors: string[]; points: Point[]; strength: number };
export function neutral(): Colors {
  return {
    v: 1,
    colors: [],
    points: [
      [14, 24],
      [55, 82],
      [89, 20],
    ],
    strength: 36,
  };
}
export function parse(raw: string): Colors {
  if (raw && raw.length <= 256)
    try {
      const c: Colors = JSON.parse(raw);
      if (
        c.v === 1 &&
        Array.isArray(c.colors) &&
        c.colors.length <= 3 &&
        c.colors.every((h) => typeof h === "string" && /^#[a-f0-9]{6}$/i.test(h)) &&
        Array.isArray(c.points) &&
        c.points.length === 3 &&
        c.points.every(
          (p) =>
            Array.isArray(p) &&
            p.length === 2 &&
            p.every((n) => Number.isInteger(n) && n >= 8 && n <= 92),
        ) &&
        Number.isInteger(c.strength) &&
        c.strength >= 0 &&
        c.strength <= 60
      )
        return c;
    } catch {
      /* Ignore incomplete legacy preferences. */
    }
  return neutral();
}
let draft = $state.raw<Colors | null>(null);
export const preview = (next: Colors | null) => {
  draft = next;
};
export const current = (raw: string) => draft ?? parse(raw);
export const wash = (c: Colors) =>
  c.colors
    .map(
      (hex, i) =>
        "radial-gradient(ellipse 66% 105% at " +
        c.points[i]![0] +
        "% " +
        c.points[i]![1] +
        "%, " +
        hex +
        ", transparent)",
    )
    .join(",") || "none";
