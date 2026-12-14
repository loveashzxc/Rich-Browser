import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import WorkThread from "../components/WorkThread.svelte";
import WorkCanvas from "../components/WorkCanvas.svelte";
import { environmentItems } from "../lib/project-environment";
import { environmentRequests } from "../lib/project-environment-thread";
import { environmentStages } from "../lib/project-environment-board";
import { projection, snapshot } from "./environment-fixtures";
import type { CanvasItem, CanvasLink } from "../lib/canvas-model";

const messages = [
  "Compare quiet keyboards",
  "Show me the quietest one",
  "And the wireless ones",
] as const;

test("three messages stand as three request cards, and one bad card never blanks the canvas", async () => {
  await page.viewport(1200, 800);
  const state = structuredClone(projection);
  const first = state.executions[0]!;
  first.spec.request = messages[0];
  state.executions = messages.slice(1).map((request, index) => {
    const next = structuredClone(first);
    next.id = `continuation-${index + 1}`;
    next.spec.request = request;
    return next;
  });
  state.executions.unshift(first);
  state.work.objective = messages.at(-1)!;
  const scene = {
    ...snapshot,
    elements: snapshot.elements.slice(0, 1),
    view: {
      ...snapshot.view,
      placements: [{ element: "objective-card", x: 0, y: 0, width: 320, height: 150 }],
    },
  };
  const objectives = new Map([["objective", state]]);
  const stages = environmentStages(scene, objectives);
  const requests = environmentRequests(stages);
  const items: CanvasItem[] = [
    ...environmentItems(scene, [], [], objectives),
    ...requests.items,
    // Everything a producer can get wrong, in one card and one edge.
    { id: "", title: "x".repeat(900), kind: "Finding", detail: "y".repeat(5000), status: "" },
  ];
  const links: CanvasLink[] = [
    ...requests.links,
    { id: "dangling", source: "objective-card", target: "gone", kind: "reference" },
  ];
  const screen = await render(WorkCanvas, {
    items,
    links,
    authoritative: new Set(["objective-card"]),
    initialView: {
      positions: { "objective-card": { x: 0, y: 0 }, ...requests.positions },
      viewport: { x: 24, y: 24, zoom: 0.4 },
    },
    oninspect: vi.fn(),
  });
  screen.container.style.width = "1200px";
  screen.container.style.height = "800px";
  for (const message of messages)
    await expect.element(screen.getByText(message, { exact: true })).toBeVisible();
  expect(screen.container.textContent).not.toContain("cannot be displayed");
  const cards = [...screen.container.querySelectorAll(".request")].map((card) =>
    card.getBoundingClientRect(),
  );
  expect(cards).toHaveLength(3);
  for (const [index, card] of cards.slice(1).entries())
    expect(card.top).toBeGreaterThan(cards[index]!.bottom);
  await screen.unmount();
});

test("the conversation reveals older requests without changing the execution target", async () => {
  const state = structuredClone(projection);
  const first = state.executions[0]!;
  state.executions = Array.from({ length: 28 }, (_, index) => {
    const next = structuredClone(first);
    next.id = "message-" + index;
    next.spec.request = "Request " + index;
    return next;
  });
  const scene = { ...snapshot, elements: snapshot.elements.slice(0, 1) };
  const stages = environmentStages(scene, new Map([["objective", state]]));
  expect(stages).toHaveLength(28);
  const reveal = vi.fn();
  const screen = await render(WorkThread, { stages, active: true, askedAt: new Map(), reveal });
  expect(screen.container.querySelectorAll("article")).toHaveLength(24);
  await screen.getByRole("button", { name: "Earlier messages" }).click();
  expect(screen.container.querySelectorAll("article")).toHaveLength(28);
  await screen.getByText("Request 0", { exact: true }).click();
  expect(reveal).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Work canvas" }).first().click();
  expect(reveal).toHaveBeenCalledWith(stages[0]!.card);
});

function conversation(count: number) {
  const state = structuredClone(projection);
  const first = state.executions[0]!;
  state.executions = Array.from({ length: count }, (_, index) => {
    const next = structuredClone(first);
    next.id = "message-" + index;
    next.spec.request = "Request " + index;
    return next;
  });
  const scene = { ...snapshot, elements: snapshot.elements.slice(0, 1) };
  return environmentStages(scene, new Map([["objective", state]]));
}

async function thread(stages: ReturnType<typeof conversation>) {
  await page.viewport(900, 600);
  const screen = await render(WorkThread, {
    stages,
    active: true,
    askedAt: new Map(),
    reveal: vi.fn(),
  });
  screen.container.style.height = "420px";
  // Sized only now: the same messages again, as the next run event would.
  await screen.rerender({ stages: [...stages] });
  const log = screen.container.querySelector<HTMLElement>(".conversation")!;
  const fromEnd = () => log.scrollHeight - log.clientHeight - log.scrollTop;
  const within = (text: string) => {
    const node = screen.getByText(text, { exact: true }).element();
    const box = node.getBoundingClientRect();
    const room = log.getBoundingClientRect();
    return box.top >= room.top && box.bottom <= room.bottom;
  };
  return { screen, log, fromEnd, within };
}

test("a card's record is brought into the conversation, older pages included", async () => {
  const stages = conversation(60);
  const { screen, within } = await thread(stages);
  const show = screen.component.show;
  expect(await show("deleted-card")).toBe(false);
  expect(screen.container.querySelectorAll("article")).toHaveLength(24);
  expect(await show(stages[2]!.card)).toBe(true);
  await expect.poll(() => within("Request 2")).toBe(true);
  expect(screen.container.querySelectorAll("article")).toHaveLength(60);
  expect(document.activeElement?.textContent).toContain("Request 2");
  await screen.unmount();
});

test("new messages never pull the reader down, and one button goes to them", async () => {
  const stages = conversation(12);
  const { screen, log, fromEnd, within } = await thread(stages.slice(0, 10));
  const button = () => screen.container.querySelector<HTMLButtonElement>(".latest");
  await expect.poll(fromEnd).toBeLessThan(36);
  log.scrollTop = 0;
  log.dispatchEvent(new Event("scroll"));
  expect(button()).toBeNull();
  await screen.rerender({ stages });
  await expect.poll(button).not.toBeNull();
  expect(button()!.textContent?.trim()).toBe("Jump to new messages");
  expect(log.scrollTop).toBe(0);
  button()!.click();
  await expect.poll(() => within("Request 11")).toBe(true);
  await expect.poll(button).toBeNull();
  await screen.unmount();
});

test("a thousand messages: reading the middle holds still while they arrive, then returns", async () => {
  const stages = conversation(1000);
  const { screen, log, fromEnd, within } = await thread(stages.slice(0, 999));
  const button = () => screen.container.querySelector<HTMLButtonElement>(".latest");
  expect(screen.container.querySelectorAll("article")).toHaveLength(24);
  await expect.poll(fromEnd).toBeLessThan(36);
  expect(await screen.component.show(stages[500]!.card)).toBe(true);
  await expect.poll(() => within("Request 500")).toBe(true);
  expect(screen.container.querySelectorAll("article").length).toBeLessThanOrEqual(504);
  const record = () => screen.getByText("Request 500", { exact: true }).element();
  const held = record().getBoundingClientRect().top;

  // The last answer grows, then a new message arrives.
  const answered = (text: string) => ({
    ...stages[998]!,
    reply: {
      id: "answer",
      view: { id: "answer", kind: "reply" as const, headline: "", text, points: [] },
    },
  });
  const grown = [...stages.slice(0, 998), answered("First words.")];
  await screen.rerender({ stages: grown as typeof stages });
  await expect.poll(button).not.toBeNull();
  await screen.rerender({
    stages: [
      ...stages.slice(0, 998),
      answered("First words. ".repeat(40)),
      stages[999]!,
    ] as typeof stages,
  });
  await new Promise((done) => setTimeout(done, 100));
  expect(Math.abs(record().getBoundingClientRect().top - held)).toBeLessThan(2);
  expect(log.scrollTop).toBeGreaterThan(0);
  button()!.click();
  await expect.poll(() => within("Request 999")).toBe(true);
  await expect.poll(button).toBeNull();
  await screen.unmount();
});

test("growth of the last answer alone is news to a reader above it", async () => {
  const stages = conversation(10);
  const answered = (text: string) =>
    [
      ...stages.slice(0, 9),
      {
        ...stages[9]!,
        reply: {
          id: "answer",
          view: { id: "answer", kind: "reply" as const, headline: "", text, points: [] },
        },
      },
    ] as typeof stages;
  const { screen, log } = await thread(answered("Short."));
  log.scrollTop = 0;
  log.dispatchEvent(new Event("scroll"));
  await screen.rerender({ stages: answered("Short. And then much more.") });
  await expect.poll(() => screen.container.querySelector(".latest")).not.toBeNull();
  expect(log.scrollTop).toBe(0);
  await screen.unmount();
});
