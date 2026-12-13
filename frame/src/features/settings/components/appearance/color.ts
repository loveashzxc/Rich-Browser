export function hsv(hex: string) {
  const [r, g, b] = [1, 3, 5].map((i) => Number.parseInt(hex.slice(i, i + 2), 16) / 255) as [
    number,
    number,
    number,
  ];
  const v = Math.max(r, g, b),
    d = v - Math.min(r, g, b);
  const h =
    d === 0 ? 0 : 60 * (v === r ? (g - b) / d : v === g ? (b - r) / d + 2 : (r - g) / d + 4);
  return { h: (h + 360) % 360, s: v ? d / v : 0, v };
}
export function hex(h: number, s: number, v: number) {
  return (
    "#" +
    [5, 3, 1]
      .map((n) => {
        const k = (n + h / 60) % 6;
        return Math.round(255 * v * (1 - s * Math.max(0, Math.min(k, 4 - k, 1))))
          .toString(16)
          .padStart(2, "0");
      })
      .join("")
  );
}
