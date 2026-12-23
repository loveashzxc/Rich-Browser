import { describe, expect, test } from "vitest";
import { placeAt } from "../lib/place";

const page = { x: 610, y: 48, width: 500, height: 600 };
const at = (x: number, y: number, width = 360, height = 46) => ({ x, y, width, height });

describe("placeAt", () => {
  test("hangs under the field, as wide as it", () => {
    expect(placeAt(at(650, 200), page, 200, 700)).toEqual({
      left: 650,
      width: 360,
      edge: 254,
      above: false,
      room: 386,
    });
  });

  test("stands over the field when only there is room", () => {
    const place = placeAt(at(650, 560), page, 200, 700);
    expect(place).toMatchObject({ above: true, edge: 148, room: 496 });
  });

  test("never leaves the page's own part of the window", () => {
    for (const x of [610, 700, 1000, 1109])
      for (const y of [48, 120, 300, 500, 640])
        for (const width of [1, 40, 360, 500])
          for (const tall of [100, 190, 274]) {
            const place = placeAt(at(x, y, width, 8), page, tall, 700);
            if (!place) continue;
            expect(place.left).toBeGreaterThanOrEqual(page.x);
            expect(place.left + place.width).toBeLessThanOrEqual(page.x + page.width);
            const top = place.above ? 700 - place.edge - place.room : place.edge;
            expect(top).toBeGreaterThanOrEqual(page.y);
            expect(top + place.room).toBeLessThanOrEqual(page.y + page.height);
          }
  });

  test("gives up where a page has no room for it", () => {
    expect(placeAt(at(610, 90), { ...page, height: 200 }, 190, 700)).toBeNull();
    expect(placeAt(at(610, 90, 100), { ...page, width: 150 }, 190, 700)).toBeNull();
  });
});
