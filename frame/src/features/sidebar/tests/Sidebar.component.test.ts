import { afterEach, describe, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { flushSync, tick } from "svelte";
import * as sidebar from "$session/sidebar-mode.svelte";
import * as attention from "$session/attention.svelte";
import * as tools from "$session/tools.svelte";
import { commands } from "$shared/ipc/bindings";
import SidebarHost from "./SidebarHost.svelte";

const native = vi.hoisted(() => ({
  set: vi.fn(async () => ({ accepted: true, operation_id: null })),
  guide: vi.fn(async (_width: number | null) => true),
}));
vi.mock("$shared/lib/motion", async (original) => ({
  ...(await original<typeof import("$shared/lib/motion")>()),
  duration: () => 300,
  reducedMotion: () => false,
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => (key === "sidebar.mode" ? "hidden" : null),
    settingSet: native.set,
    surfaceRimSet: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarSetHidden: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: native.guide,
  });
});

afterEach(async () => {
  await cleanup();
  sidebar.holdShown(false);
  tools.close();
  vi.useRealTimers();
  vi.restoreAllMocks();
});

async function peek(panel = "") {
  await sidebar.init();
  await render(SidebarHost, { panel });
  const aside = document.querySelector<HTMLElement>(".browser-sidebar")!;
  window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: true } }));
  await expect.poll(() => aside.dataset.peek).toBe("true");
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  return aside;
}

// A click leaves the real pointer where it was, over every card a later test
// brings out, and a card rightly stays under a resting pointer.
async function restPointerAway() {
  const spot = document.createElement("div");
  spot.style.cssText = "position:fixed;right:0;bottom:0;width:8px;height:8px;z-index:9999";
  document.body.append(spot);
  await userEvent.hover(spot);
  spot.remove();
}

async function leave(aside: HTMLElement) {
  window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: false } }));
  aside.dispatchEvent(new PointerEvent("pointerleave"));
  await vi.advanceTimersByTimeAsync(1000);
}

test("a live Essential without a panel does not hold the card open", async () => {
  const aside = await peek();
  expect(aside.querySelector('.essential[data-open="true"]')).not.toBeNull();
  await userEvent.click(aside.querySelector<HTMLButtonElement>(".essential button")!);
  await restPointerAway();
  await leave(aside);
  expect(aside.dataset.peek).toBeUndefined();
});

test("the card stays while native has the pointer over it, and goes when it leaves", async () => {
  const aside = await peek();
  window.dispatchEvent(
    new CustomEvent("zephium:sidebar-edge", { detail: { near: false, over: true } }),
  );
  aside.dispatchEvent(new PointerEvent("pointerleave"));
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBe("true");
  window.dispatchEvent(
    new CustomEvent("zephium:sidebar-edge", { detail: { near: false, over: false } }),
  );
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBeUndefined();
});

test("a tool floats outside the column: it neither mounts here nor brings the card out", async () => {
  const aside = await peek();
  await leave(aside);
  expect(aside.dataset.peek).toBeUndefined();
  tools.open("notes");
  await vi.advanceTimersByTimeAsync(1000);
  expect(tools.activeTool()).toBe("notes");
  expect(aside.dataset.peek).toBeUndefined();
  expect(aside.querySelector(".sidebar-tool-panel")).toBeNull();
});

test.each(["ui-disclosure-panel", "capture"])("an open %s holds the card", async (panel) => {
  const aside = await peek(panel);
  await leave(aside);
  expect(aside.dataset.peek).toBe("true");
});

test("attention still holds the card until released", async () => {
  const aside = await peek();
  const release = attention.hold();
  try {
    await leave(aside);
    expect(aside.dataset.peek).toBe("true");
  } finally {
    release();
  }
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBeUndefined();
});

test("a stale input in unfocused chrome does not hold the card", async () => {
  const aside = await peek();
  const input = aside.querySelector("input")!;
  input.focus();
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
  window.dispatchEvent(new Event("blur"));
  await leave(aside);
  expect(document.activeElement).toBe(input);
  expect(aside.dataset.peek).toBeUndefined();
});

test("keyboard focus between sidebar controls keeps the card visible", async () => {
  const aside = await peek();
  vi.spyOn(document, "hasFocus").mockReturnValue(true);
  const input = aside.querySelector("input")!;
  input.focus();
  await userEvent.keyboard("{Tab}");
  const control = aside.querySelector("input + button")!;
  expect(document.activeElement).toBe(control);
  expect(control.matches(":focus-visible")).toBe(true);
  await leave(aside);
  expect(aside.dataset.peek).toBe("true");
  (control as HTMLElement).blur();
  await vi.advanceTimersByTimeAsync(1000);
  expect(aside.dataset.peek).toBeUndefined();
});

test("Windows hidden card resizes once from its guide", async () => {
  const aside = await peek();
  // The default width follows the window, so the drag is measured from it.
  const from = Number.parseInt(aside.style.width, 10);
  const held = `${from}px`;
  const guide = native.guide;
  const handle = aside.querySelector<HTMLElement>('[aria-label="Resize sidebar"]')!;
  expect(handle.getAttribute("aria-disabled")).toBe("false");
  expect(handle.dataset.tauriDragRegion).toBe("false");
  expect(handle.classList.contains("pointer-events-none")).toBe(false);
  // Synthetic pointer events have no browser pointer to capture.
  const capture = vi.spyOn(handle, "setPointerCapture").mockImplementation(() => {});
  handle.dispatchEvent(
    new PointerEvent("pointerdown", { bubbles: true, button: 0, clientX: 240, pointerId: 1 }),
  );
  expect(capture).toHaveBeenCalledWith(1);
  expect(sidebar.sidebarResizeActive()).toBe(true);
  handle.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: 340, pointerId: 1 }),
  );
  // The card holds its width while native draws the guide where it will land.
  await expect.poll(() => guide.mock.lastCall?.[0]).toBe(from + 100);
  expect(aside.style.width).toBe(held);
  expect(sidebar.sidebarResizeActive()).toBe(true);
  await leave(aside);
  expect(aside.dataset.peek).toBe("true");
  handle.dispatchEvent(
    new PointerEvent("pointermove", { bubbles: true, clientX: 56, pointerId: 1 }),
  );
  await expect.poll(() => guide.mock.lastCall?.[0]).toBe(180);
  expect(aside.style.width).toBe(held);
  handle.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, clientX: 56, pointerId: 1 }));
  await tick();
  expect(guide).toHaveBeenLastCalledWith(null);
  expect(aside.style.width).toBe("180px");
  expect(sidebar.sidebarResizeActive()).toBe(false);
  expect(sidebar.sidebarMode()).toBe("hidden");
  expect(native.set).toHaveBeenCalledWith("sidebar.width", "180");
});

test("Escape in the column is the floating host's business, not the sidebar's", async () => {
  await sidebar.init();
  const screen = await render(SidebarHost);
  tools.open("notes");
  const field = screen
    .getByRole("textbox", { name: "Sidebar field" })
    .element() as HTMLInputElement;
  field.focus();
  await userEvent.keyboard("{Escape}");
  // The sidebar no longer closes tools; the shell's panel host does.
  expect(tools.activeTool()).toBe("notes");
  expect(document.activeElement).toBe(field);
});

describe("the card's peek", () => {
  for (const interruption of ["pin", "visible", "unmount", "reload"] as const) {
    test(`${interruption} ends a peek exactly once`, async () => {
      const native = vi.spyOn(commands, "sidebarPeek");
      const aside = await peek();
      await expect.poll(() => native.mock.calls.some(([raised]) => raised)).toBe(true);
      if (["pin", "visible"].includes(interruption)) {
        window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: false } }));
        aside.dispatchEvent(new PointerEvent("pointerleave"));
        await vi.advanceTimersByTimeAsync(520);
        if (interruption === "pin") flushSync(() => sidebar.setMode("default"));
        if (interruption === "visible") flushSync(() => sidebar.holdShown(true));
      } else if (interruption === "unmount") {
        await cleanup();
      } else {
        window.dispatchEvent(new Event("pagehide"));
      }
      await vi.advanceTimersByTimeAsync(1000);
      await cleanup();
      expect(native.mock.calls.filter(([raised]) => !raised)).toHaveLength(1);
    });
  }

  test("unmount cancels a queued peek animation", async () => {
    await sidebar.init();
    await render(SidebarHost);
    const native = vi.spyOn(commands, "sidebarPeek");
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, "requestAnimationFrame").mockImplementation((callback) => {
      frames.push(callback);
      return frames.length;
    });
    window.dispatchEvent(new CustomEvent("zephium:sidebar-edge", { detail: { near: true } }));
    await Promise.resolve();
    await cleanup();
    const raisesBeforeFrames = native.mock.calls.filter(([raised]) => raised).length;
    expect(raisesBeforeFrames).toBe(0);
    for (const callback of frames) callback(performance.now());
    expect(native.mock.calls.filter(([raised]) => raised)).toHaveLength(raisesBeforeFrames);
    expect(native.mock.calls.filter(([raised]) => !raised)).toHaveLength(0);
  });
});
