import { expect, test } from "vitest";
import { when } from "../lib/format";

test("a copy from another day is written with its date and time", () => {
  const then = new Date(2023, 10, 14, 9, 30).getTime() / 1000;
  expect(when(then)).toMatch(/November 14.*9:30/);
});

test("a copy from today is written with its time only", () => {
  const now = new Date();
  now.setHours(9, 30, 0, 0);
  expect(when(now.getTime() / 1000)).toMatch(/^9:30/);
});
