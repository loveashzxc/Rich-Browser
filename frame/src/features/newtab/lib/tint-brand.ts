/**
 * The brand tint of the new tab surface: how the chosen colour points light
 * the monogram, its caption and the search mark. A pure calculation over the
 * light/dark ground, the field's position, at most three points and a
 * strength — the editor (stage 6) will drive it live; until then it is fed
 * no colours, which lands exactly on the approved defaults in both themes.
 */
export type TintBrandInput = {
  light: boolean;
  upper: boolean;
  /** Up to three hex colours, in the order their points were placed. */
  colors: readonly string[];
  /** Percentage positions matching `colors`. */
  points: readonly (readonly [number, number])[];
  /** 0 to 60. */
  strength: number;
};

export type TintBrand = {
  /** The wash ground the page's brand glow is mixed from. */
  brand: string;
  /** The monogram's own colour. */
  letter: string;
  /** The caption's colour, a step further from the ground than the letter. */
  caption: string;
  /** The small search mark's colour. */
  control: string;
  /** Layered radial fields for `--wash`, or `none` without colours. */
  wash: string;
  /** The CSS wash opacity driver, strength as a plain fraction. */
  amount: number;
};

type Rgb = readonly [number, number, number];

const mix = (a: readonly number[], b: readonly number[], k: number): number[] =>
  a.map((v, i) => v + (b[i]! - v) * k);

const rgb = (a: readonly number[]): string =>
  `rgb(${a.map((v) => Math.max(0, Math.min(255, Math.round(v)))).join(" ")})`;

/** The layered radial fields the points paint, in the order they were placed. */
export function brandWash(
  colors: readonly string[],
  points: readonly (readonly [number, number])[],
): string {
  if (!colors.length) return "none";
  return colors
    .map((color, i) => {
      const [x, y] = points[i] ?? [50, 50];
      return `radial-gradient(ellipse 66% 105% at ${x}% ${y}%, ${color}, transparent)`;
    })
    .join(", ");
}

export function tintBrand(input: TintBrandInput): TintBrand {
  const { light, upper, colors, points, strength } = input;
  const base: Rgb = light ? [247, 246, 244] : [30, 30, 34];
  let sum: number[] = [0, 0, 0];
  let rest = 1;
  colors.forEach((value, i) => {
    const [x, y] = points[i] ?? [50, 50];
    const w = rest * Math.max(0.01, 1 - Math.hypot((50 - x) / 66, ((upper ? 49 : 34) - y) / 105));
    sum = sum.map((n, j) => n + Number.parseInt(value.slice(1 + j * 2, 3 + j * 2), 16) * w);
    rest -= w;
  });
  const scaled = sum.map((n) => n / (1 - rest));
  const hue: Rgb = colors.length ? [scaled[0]!, scaled[1]!, scaled[2]!] : base;
  const amount = colors.length ? strength / 60 : 0;
  const bg = mix(base, hue, 1 - (1 - 0.4 * amount) * (1 - ((0.85 * strength) / 100) * (1 - rest)));
  const lift = light ? -1 : 1;
  const ink = (delta: number) => rgb(mix(bg, hue, amount * 0.12).map((v) => v + delta * lift));
  return {
    brand: rgb(mix(base, hue, amount)),
    letter: ink(33),
    caption: ink(51),
    control: rgb(mix(light ? [54, 52, 55] : [219, 219, 224], hue, amount * 0.46)),
    wash: brandWash(colors, points),
    amount: strength / 100,
  };
}
