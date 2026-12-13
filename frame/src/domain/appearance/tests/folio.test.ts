import { test, expect } from "vitest";
import { parse, neutral, wash } from "../folio.svelte";
test("arbitrary color coordinates and strength round trip", () => {
  const c = { ...neutral(), colors: ["#ff3e1a", "#12ab34"], strength: 60 };
  expect(parse(JSON.stringify(c))).toEqual(c);
  expect(wash(parse(JSON.stringify(c)))).toContain("55% 82%, #12ab34");
  for (const bad of [
    { strength: 61 },
    { colors: ["url(x)"] },
    {
      points: [
        [14, 24],
        [55, 82],
        [93, 20],
      ],
    },
    { v: 2 },
    { colors: Array(4).fill("#123456") },
  ])
    expect(parse(JSON.stringify({ ...c, ...bad }))).toEqual(neutral());
  expect(wash(parse(""))).toBe("none");
});
