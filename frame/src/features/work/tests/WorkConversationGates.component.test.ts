// The Work acceptance rows a component test can hold: B04 (a decision asked
// while the conversation is away), B07 (another Space and profile) and B08
// (leaving and coming back, keys, reduced motion).
import "$styles/global.css";
import { expect, onTestFinished, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { WorkEnvironmentSession } from "$domain/work-environment";
import { workSession } from "$domain/work";
import type { WorkCallV1, WorkRuntimeProjection, WorkStepFact } from "$shared/ipc/bindings";
import WorkEnvironmentWorkspace from "../components/WorkEnvironmentWorkspace.svelte";
import { airbnbBook, runWith, tripPage } from "./ask-fixtures";
import { projection, snapshot } from "./environment-fixtures";

const native = vi.hoisted(() => ({ call: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockComposerBindings } = await import("./composer-fixtures");
  return mockComposerBindings({ faviconProbe: async () => true, workCall: native.call });
});

/** A work whose run waits on a confirm, as one profile and Space see it. */
function waiting(profile: string, request: string): WorkRuntimeProjection {
  const state = structuredClone(projection);
  state.work.profile = profile;
  // The run read the site before it asked, so the question has its part's row.
  const run = runWith([
    {
      id: "read-airbnb",
      turn: 1,
      kind: { kind: "read", url: tripPage.url },
      status: "succeeded",
    } as WorkStepFact,
    airbnbBook,
  ]);
  run.spec.request = request;
  state.executions = [run];
  state.owners = [{ execution: run.id, owner: "owner" }];
  return state;
}

/** Answers projection reads for every profile; `held` profiles answer when released. */
function serve(projections: Map<string, WorkRuntimeProjection>, held = new Set<string>()) {
  const releases: (() => void)[] = [];
  native.call.mockImplementation(async (profile: string, call: WorkCallV1) => {
    const state = projections.get(profile);
    const reply =
      state && call.kind === "query" && call.request.query.kind === "projection"
        ? { kind: "projection", projection: state }
        : { kind: "error", error: "not_found" };
    if (held.has(profile)) await new Promise<void>((done) => releases.push(done));
    return { version: 1, profile, reply };
  });
  return () => releases.splice(0).forEach((release) => release());
}

function sessions(profile: string, space: string, state: WorkRuntimeProjection) {
  const environment = new WorkEnvironmentSession(profile, space);
  environment.snapshot = { ...structuredClone(snapshot), profile, space };
  environment.snapshot.elements = environment.snapshot.elements.slice(0, 1);
  environment.selected = snapshot.id;
  const objective = workSession(profile)!;
  vi.spyOn(objective, "start").mockResolvedValue();
  vi.spyOn(objective, "open").mockImplementation(async () => {
    objective.selected = "objective";
    objective.projection = structuredClone(state);
    return true;
  });
  const dispose = () => {
    environment.dispose();
    objective.dispose();
  };
  return { environment, objective, dispose };
}

async function mount(environment: WorkEnvironmentSession, width = 1200) {
  await page.viewport(1300, 800);
  const screen = await render(WorkEnvironmentWorkspace, {
    session: environment,
    tabs: [],
    spaceName: "Personal",
    aiEnabled: true,
    onopen: vi.fn(),
    onnewtab: vi.fn(),
  });
  const root = screen.container.querySelector(".environment") as HTMLElement;
  root.style.height = "720px";
  root.style.width = `${width}px`;
  return { screen, root };
}

/** The island says the run waits; its question opens from there. */
async function ask(screen: Awaited<ReturnType<typeof mount>>["screen"]) {
  await expect.poll(() => buttons(screen.container, "Show").length).toBe(1);
  await screen.getByRole("button", { name: "Show", exact: true }).click();
  await expect.poll(() => buttons(screen.container, book).length).toBe(1);
  // The camera is still on its way there.
  await new Promise((done) => setTimeout(done, 600));
}
const settle = (ms = 250) => new Promise((done) => setTimeout(done, ms));
const book = "Request to book";
const buttons = (root: ParentNode, name: string) =>
  [...root.querySelectorAll("button")].filter((button) => button.textContent?.trim() === name);
const field = (root: ParentNode) => root.querySelector<HTMLTextAreaElement>(".work-bar textarea")!;

test("B04: with the conversation away, the question and Stop stay, one press is sent and a refusal shows", async () => {
  const state = waiting("gate-profile", "Book the flat");
  serve(new Map([["gate-profile", state]]));
  const { environment, objective, dispose } = sessions("gate-profile", "space", state);
  let answer: (sent: boolean) => void = () => {};
  const execute = vi
    .spyOn(objective, "execute")
    .mockImplementation(() => new Promise((done) => (answer = done)));
  const { screen } = await mount(environment);
  await screen.getByRole("button", { name: "Canvas", exact: true }).click();
  expect(screen.container.querySelector<HTMLElement>(".thread")!.hidden).toBe(true);

  await expect.element(screen.getByText(/Waiting for you on airbnb/)).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  // Out of the frame: Show brings the question's card into it.
  const canvas = () => screen.container.querySelector(".svelte-flow")!.getBoundingClientRect();
  const question = () => buttons(screen.container, book)[0]!.getBoundingClientRect();
  await expect.poll(() => buttons(screen.container, book).length).toBe(1);
  await settle(1500);
  // The person drags the canvas away from the question.
  const pane = screen.container.querySelector<HTMLElement>(".svelte-flow__pane")!;
  for (let drag = 0; drag < 3; drag++)
    await userEvent.dragAndDrop(pane, pane, {
      sourcePosition: { x: 20, y: 420 },
      targetPosition: { x: 1000, y: 420 },
    });
  await settle(400);
  expect(question().left).toBeGreaterThan(canvas().right);
  await ask(screen);
  const card = question();
  expect(card.left).toBeGreaterThanOrEqual(canvas().left);
  expect(card.right).toBeLessThanOrEqual(canvas().right);
  expect(card.top).toBeGreaterThanOrEqual(canvas().top);
  expect(card.bottom).toBeLessThanOrEqual(canvas().bottom);
  const press = screen.getByRole("button", { name: book, exact: true });
  await expect.element(press).toBeVisible();
  await press.dblClick({ force: true });
  await settle();
  expect(execute.mock.calls.length).toBe(1);
  await expect.element(press).toBeDisabled();

  answer(false);
  await expect
    .element(screen.getByRole("alert").first())
    .toHaveTextContent("That didn't go through");
  await expect.element(press).toBeEnabled();
  await expect.element(screen.getByRole("button", { name: "Stop", exact: true })).toBeVisible();
  expect(execute.mock.calls.length).toBe(1);
  await screen.unmount();
  dispose();
});

test("B07: another profile and Space never shows the first one's words, request or decision", async () => {
  const first = waiting("first-profile", "Book the flat in the first profile");
  const second = waiting("second-profile", "Second profile's own request");
  second.executions = [];
  second.owners = [];
  const held = new Set<string>();
  const release = serve(
    new Map([
      ["first-profile", first],
      ["second-profile", second],
    ]),
    held,
  );
  const a = sessions("first-profile", "first-space", first);
  let answer: (sent: boolean) => void = () => {};
  const execute = vi
    .spyOn(a.objective, "execute")
    .mockImplementation(() => new Promise((done) => (answer = done)));
  const shown = await mount(a.environment);
  await ask(shown.screen);
  await userEvent.fill(field(shown.screen.container), "A draft for the first profile");
  await shown.screen.getByRole("button", { name: book, exact: true }).click();
  await expect.poll(() => execute.mock.calls.length).toBe(1);
  // A read of the first profile is still out when the person moves on.
  held.add("first-profile");
  void a.environment.refresh();
  // The host keys the workspace by profile and Space: the first one is taken down.
  await shown.screen.unmount();

  const b = sessions("second-profile", "second-space", second);
  const other = vi.spyOn(b.objective, "execute");
  const next = await mount(b.environment);
  await expect.poll(() => field(next.screen.container)).toBeTruthy();
  held.clear();
  // The first profile's read and its decision both arrive now.
  release();
  answer(false);
  await settle(600);
  const text = () => next.screen.container.textContent ?? "";
  expect(text()).not.toContain("first profile");
  expect(text()).not.toContain("$4,212");
  expect(buttons(next.screen.container, book)).toHaveLength(0);
  expect(next.screen.container.querySelector('[role="alert"]')).toBeNull();
  expect(field(next.screen.container).value).toBe("");
  expect(other).not.toHaveBeenCalled();
  await next.screen.unmount();

  const again = await mount(a.environment);
  await expect
    .poll(() => field(again.screen.container)?.value)
    .toBe("A draft for the first profile");
  await settle(600);
  // Coming back sends nothing by itself.
  expect(execute.mock.calls.length).toBe(1);
  expect(again.screen.container.textContent).not.toContain("Second profile");
  await again.screen.unmount();
  a.dispose();
  b.dispose();
});

/** Listeners and observers that are on the window and document now. */
function watched() {
  const listeners = new Set<string>();
  const ids = new Map<unknown, number>();
  const id = (value: unknown) => ids.get(value) ?? ids.set(value, ids.size).size - 1;
  for (const [name, target] of [
    ["window", window],
    ["document", document],
  ] as const) {
    const add = target.addEventListener.bind(target);
    const remove = target.removeEventListener.bind(target);
    const key = (type: string, listener: unknown, options?: unknown) =>
      `${name}:${type}:${id(listener)}:${typeof options === "boolean" ? options : !!(options as AddEventListenerOptions | undefined)?.capture}`;
    vi.spyOn(target, "addEventListener").mockImplementation(
      (type: string, listener: EventListenerOrEventListenerObject, options?: unknown) => {
        listeners.add(key(type, listener, options));
        add(type, listener, options as AddEventListenerOptions);
      },
    );
    vi.spyOn(target, "removeEventListener").mockImplementation(
      (type: string, listener: EventListenerOrEventListenerObject, options?: unknown) => {
        listeners.delete(key(type, listener, options));
        remove(type, listener, options as EventListenerOptions);
      },
    );
  }
  const observers = new Set<ResizeObserver>();
  const Native = window.ResizeObserver;
  window.ResizeObserver = class extends Native {
    observe(target: Element, options?: ResizeObserverOptions) {
      observers.add(this);
      super.observe(target, options);
    }
    disconnect() {
      observers.delete(this);
      super.disconnect();
    }
  };
  onTestFinished(() => {
    window.ResizeObserver = Native;
    vi.restoreAllMocks();
  });
  return () => ({ listeners: listeners.size, observers: observers.size });
}

test("B08: five rounds of collapsing, leaving and coming back leave no more listeners or observers", async () => {
  const count = watched();
  const state = waiting("cycle-profile", "Book the flat");
  serve(new Map([["cycle-profile", state]]));
  const { environment, objective, dispose } = sessions("cycle-profile", "space", state);
  const execute = vi.spyOn(objective, "execute").mockResolvedValue(true);
  const rounds: { listeners: number; observers: number }[] = [];
  for (let round = 0; round < 5; round++) {
    const { screen } = await mount(environment);
    await ask(screen);
    await screen.getByRole("button", { name: "Canvas", exact: true }).click();
    await screen.getByRole("button", { name: "Conversation", exact: true }).click();
    await screen.unmount();
    await settle(400);
    rounds.push(count());
  }
  expect(rounds[4], JSON.stringify(rounds)).toEqual(rounds[1]);
  expect(execute).not.toHaveBeenCalled();
  dispose();
});

test("B08: Escape and an IME's Enter confirm and send nothing; Tab follows what is shown", async () => {
  document.documentElement.dataset.reduceMotion = "true";
  onTestFinished(() => void delete document.documentElement.dataset.reduceMotion);
  const state = waiting("keys-profile", "Book the flat");
  serve(new Map([["keys-profile", state]]));
  const { environment, objective, dispose } = sessions("keys-profile", "space", state);
  const execute = vi.spyOn(objective, "execute").mockResolvedValue(true);
  const answer = vi.spyOn(objective, "answerStep").mockResolvedValue(true);
  const { screen, root } = await mount(environment);
  await ask(screen);

  buttons(screen.container, book)[0]!.focus();
  await userEvent.keyboard("{Escape}");
  const words = field(screen.container);
  await userEvent.fill(words, "half a word");
  words.focus();
  // The Enter that ends an IME composition is not the person sending.
  words.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", isComposing: true, bubbles: true }),
  );
  await userEvent.keyboard("{Escape}");
  await settle();
  expect(execute).not.toHaveBeenCalled();
  expect(answer).not.toHaveBeenCalled();
  expect(words.value).toBe("half a word");

  /** Where Tab lands over one lap, and whether any of it cannot be seen. */
  const lap = async () => {
    const unseen: string[] = [];
    for (let step = 0; step < 40; step++) {
      await userEvent.keyboard("{Tab}");
      const at = document.activeElement as HTMLElement | null;
      if (at?.closest("[hidden], [inert]")) unseen.push(at.outerHTML.slice(0, 80));
    }
    return unseen;
  };
  expect(await lap(), "both columns").toEqual([]);
  await screen.getByRole("button", { name: "Canvas", exact: true }).click();
  expect(await lap(), "collapsed").toEqual([]);
  root.style.width = "820px";
  await settle();
  expect(await lap(), "narrow canvas").toEqual([]);
  await screen.getByRole("button", { name: "Conversation", exact: true }).click();
  expect(await lap(), "narrow conversation").toEqual([]);
  expect(execute).not.toHaveBeenCalled();
  // Nothing keeps moving under reduced motion.
  await settle(600);
  expect(
    document
      .getAnimations()
      .filter(
        (animation) =>
          animation.playState === "running" &&
          animation.effect!.getComputedTiming().iterations === Infinity,
      ),
  ).toEqual([]);
  await screen.unmount();
  dispose();
});
