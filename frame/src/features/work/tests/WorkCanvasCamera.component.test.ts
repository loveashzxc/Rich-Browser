import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import WorkCanvas from "../components/WorkCanvas.svelte";
import type { CanvasItem } from "../lib/canvas-model";

const request = (id: string, title: string): CanvasItem => ({
  id,
  type: "request",
  kind: "",
  title,
  detail: "",
  status: "",
  size: { width: 320, height: 80 },
});

test("a request just sent stands in the middle of what can be seen, clear of the island and the composer", async () => {
  await page.viewport(1200, 800);
  document.documentElement.dataset.reduceMotion = "true";
  const first = request("first", "Plan my trip");
  const screen = await render(WorkCanvas, {
    items: [first],
    links: [],
    authoritative: new Set<string>(),
    initialView: {
      positions: { first: { x: 0, y: 0 }, second: { x: 0, y: 1400 } },
      viewport: { x: 40, y: 40, zoom: 1 },
    },
    fitTopInset: 56,
    fitBottomInset: 160,
    oninspect: vi.fn(),
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  await new Promise((done) => setTimeout(done, 300));
  await screen.rerender({ items: [first, request("second", "Now the flights")] });
  const card = () =>
    screen.container.querySelector('.svelte-flow__node[data-id="second"]')?.getBoundingClientRect();
  const host = screen.container.getBoundingClientRect();
  await expect
    .poll(() => {
      const rect = card();
      return rect ? Math.round(rect.top + rect.height / 2 - host.top) : null;
    })
    .toBe(Math.round(56 + (800 - 160 - 56) / 2));
  const rect = card()!;
  expect(Math.round(rect.left + rect.width / 2 - host.left)).toBe(600);
  document.documentElement.dataset.reduceMotion = "false";
  await screen.unmount();
});

test("going to a card keeps the person's zoom and moves only as far as it takes to see it", async () => {
  await page.viewport(1200, 800);
  document.documentElement.dataset.reduceMotion = "true";
  const items = [request("near", "near"), request("far", "far"), request("tall", "tall")];
  items[2]!.size = { width: 320, height: 6000 };
  let focusCard: ((id: string) => void) | undefined;
  const screen = await render(WorkCanvas, {
    items,
    links: [],
    authoritative: new Set<string>(),
    initialView: {
      positions: { near: { x: 200, y: 200 }, far: { x: 9000, y: 6000 }, tall: { x: 0, y: 20000 } },
      viewport: { x: 24, y: 24, zoom: 0.4 },
    },
    fitTopInset: 56,
    fitBottomInset: 160,
    oninspect: vi.fn(),
    expose: (api: { focusCard: (id: string) => void }) => (focusCard = api.focusCard),
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  const view = () => {
    const layer = screen.container.querySelector<HTMLElement>(".svelte-flow__viewport")!;
    const matrix = new DOMMatrix(getComputedStyle(layer).transform);
    return { x: matrix.e, y: matrix.f, zoom: matrix.a };
  };
  const card = (id: string) =>
    screen.container.querySelector(`.svelte-flow__node[data-id="${id}"]`)!.getBoundingClientRect();
  const still = () => new Promise((done) => setTimeout(done, 150));
  const host = () => screen.container.querySelector(".svelte-flow")!.getBoundingClientRect();
  await expect.element(screen.getByText("near", { exact: true })).toBeVisible();
  await expect.poll(() => view().zoom).toBeCloseTo(0.4);
  await still();
  const before = view();

  const chosen = () =>
    [...screen.container.querySelectorAll(".svelte-flow__node.selected")].map((node) =>
      node.getAttribute("data-id"),
    );
  focusCard!("near");
  await still();
  expect(view()).toEqual(before);
  const focused = document.activeElement;
  expect(focused?.getAttribute("data-id")).toBe("near");
  expect(chosen()).toEqual(["near"]);

  // A card that is gone takes neither the camera nor the keyboard elsewhere.
  focusCard!("gone");
  await still();
  expect(view()).toEqual(before);
  expect(document.activeElement).toBe(focused);
  expect(chosen()).toEqual(["near"]);

  focusCard!("far");
  await still();
  expect(view().zoom).toBeCloseTo(0.4);
  // The card gone to is the one selected; what was selected before is not.
  expect(chosen()).toEqual(["far"]);
  expect(card("far").right).toBeLessThanOrEqual(host().right);
  expect(card("far").bottom).toBeLessThanOrEqual(host().bottom - 160);
  // The least move: the card ends by the edge it came from, not in the middle.
  expect(card("far").left - host().left).toBeGreaterThan(host().width / 2);

  // Taller than the room: its beginning is what comes into view.
  focusCard!("tall");
  await still();
  expect(view().zoom).toBeCloseTo(0.4);
  expect(card("tall").top).toBeGreaterThanOrEqual(host().top + 56);
  expect(card("tall").top).toBeLessThan(host().top + 56 + 100);
  document.documentElement.dataset.reduceMotion = "false";
  await screen.unmount();
});

test("the card's way to its record takes a press of 24 pixels and adds no height", async () => {
  await page.viewport(1200, 800);
  const screen = await render(WorkCanvas, {
    items: [{ ...request("first", "Plan my trip"), when: "14:02" }],
    links: [],
    authoritative: new Set<string>(),
    initialView: { positions: { first: { x: 200, y: 200 } }, viewport: { x: 24, y: 24, zoom: 1 } },
    oninspect: vi.fn(),
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  await expect.element(screen.getByText("Plan my trip", { exact: true })).toBeVisible();
  const button = screen.container.querySelector<HTMLElement>("button[data-show-record]")!;
  const box = button.getBoundingClientRect();
  expect(box.width).toBeGreaterThanOrEqual(24);
  expect(box.height).toBeGreaterThanOrEqual(24);
  expect(button.querySelector("svg")!.getBoundingClientRect().width).toBe(13);
  expect(button.closest("p")!.getBoundingClientRect().height).toBe(16);
  // The whole of it takes the press, corners included.
  for (const [x, y] of [
    [box.left + 1, box.top + 1],
    [box.right - 1, box.bottom - 1],
  ])
    expect(button.contains(document.elementFromPoint(x!, y!))).toBe(true);
  await screen.unmount();
});
