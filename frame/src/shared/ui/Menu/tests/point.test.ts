import { expect, test } from "vitest";
import { keepInWindow, placeAtPoint } from "../point";

const room = { width: 1000, height: 700 };
const size = { width: 240, height: 300 };

test("a menu opens below and after the pointer", () => {
  expect(placeAtPoint({ x: 100, y: 120 }, size, room)).toEqual({ x: 100, y: 120 });
});

test("it opens on the pointer's other side where the window ends", () => {
  expect(placeAtPoint({ x: 950, y: 120 }, size, room)).toEqual({ x: 710, y: 120 });
  expect(placeAtPoint({ x: 100, y: 680 }, size, room)).toEqual({ x: 100, y: 380 });
  expect(placeAtPoint({ x: 999, y: 699 }, size, room)).toEqual({ x: 752, y: 392 });
});

test("it never leaves a window too small for either side", () => {
  expect(placeAtPoint({ x: 120, y: 160 }, size, { width: 300, height: 320 })).toEqual({
    x: 52,
    y: 12,
  });
  expect(placeAtPoint({ x: -40, y: -40 }, size, room)).toEqual({ x: 8, y: 8 });
  // Larger than the window: its start stays in view and the rest scrolls.
  expect(placeAtPoint({ x: 90, y: 90 }, size, { width: 200, height: 200 })).toEqual({
    x: 8,
    y: 8,
  });
});

test("growing moves it only as far as the window's edge", () => {
  expect(keepInWindow({ x: 100, y: 120 }, { width: 240, height: 500 }, room)).toEqual({
    x: 100,
    y: 120,
  });
  expect(keepInWindow({ x: 100, y: 380 }, { width: 240, height: 400 }, room)).toEqual({
    x: 100,
    y: 292,
  });
});
