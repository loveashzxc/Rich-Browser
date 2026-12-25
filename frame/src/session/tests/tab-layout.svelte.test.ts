import { beforeEach, expect, it, vi } from "vitest";
import { tick } from "svelte";

const host = vi.hoisted(() => ({
  values: { "ui.tab-layout": "vertical" } as Record<string, string>,
  tabLayoutSet: vi.fn(async () => undefined),
  panelOverlaySet: vi.fn(async () => undefined),
  sidebarSetWidth: vi.fn(async () => undefined),
  sidebarSetHidden: vi.fn(async () => undefined),
}));

vi.mock("$domain/preferences", () => ({
  preferences: {
    init: async () => undefined,
    value: (key: string) => host.values[key] ?? "vertical",
  },
}));
vi.mock("$domain/operations", () => ({
  settle: async () => ({ outcome: "succeeded" }),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabLayoutSet: host.tabLayoutSet,
    panelOverlaySet: host.panelOverlaySet,
    surfaceRimSet: async () => {},
    sidebarSetWidth: host.sidebarSetWidth,
    sidebarSetHidden: host.sidebarSetHidden,
  });
});

beforeEach(() => {
  vi.resetModules();
  host.values["ui.tab-layout"] = "vertical";
  host.tabLayoutSet.mockClear();
  host.panelOverlaySet.mockClear();
  host.sidebarSetWidth.mockClear();
  host.sidebarSetHidden.mockClear();
});

it("seeds the column away for a stored horizontal choice, and only then", async () => {
  const vertical = await import("../tab-layout.svelte");
  const sidebar = await import("../sidebar-mode.svelte");
  expect(vertical.isHorizontal()).toBe(false);
  expect(sidebar.isHidden()).toBe(false);
});

it("puts the column away before the first render of a horizontal install", async () => {
  host.values["ui.tab-layout"] = "horizontal";
  const layout = await import("../tab-layout.svelte");
  const sidebar = await import("../sidebar-mode.svelte");
  expect(layout.isHorizontal()).toBe(true);
  expect(sidebar.isHidden()).toBe(true);
  // Seeding holds the shape only; publishing waits for init.
  expect(host.sidebarSetHidden).not.toHaveBeenCalled();
});

it("carries a switch to native geometry in both directions", async () => {
  const layout = await import("../tab-layout.svelte");
  const sidebar = await import("../sidebar-mode.svelte");
  await layout.init();
  expect(host.tabLayoutSet).toHaveBeenCalledWith(false, 56, null, false);

  host.values["ui.tab-layout"] = "horizontal";
  layout.adopt();
  expect(sidebar.isHidden()).toBe(true);
  expect(host.sidebarSetHidden).toHaveBeenCalledWith(true);
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(true, 56, null, true);

  host.values["ui.tab-layout"] = "vertical";
  layout.adopt();
  expect(sidebar.isHidden()).toBe(false);
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(false, 56, null, true);
});

it("cuts a panel over the page and lowers it on close, never resizing the band", async () => {
  host.values["ui.tab-layout"] = "horizontal";
  const layout = await import("../tab-layout.svelte");
  await layout.init();
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(true, 56, null, false);

  const owner = {};
  const panel = {
    isConnected: true,
    getBoundingClientRect: () => ({ left: 2366, top: 61, width: 48, height: 340 }),
  } as unknown as HTMLElement;
  layout.showPanel(owner, panel);
  await tick();
  await tick();
  // The panel stands over the page at its own rect; the band's published
  // height — and with it the page's rect — does not move for it.
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("solid", 2366, 61, 48, 340, 0);
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(true, 56, null, false);
  const raises = host.panelOverlaySet.mock.calls.length;
  layout.showPanel(owner, panel);
  await tick();
  await tick();
  expect(host.panelOverlaySet).toHaveBeenCalledTimes(raises);

  // A close from an older owner cannot lower a newer panel's cut.
  const newer = {};
  layout.showPanel(newer, panel);
  layout.hidePanel(owner);
  expect(host.panelOverlaySet).toHaveBeenCalledTimes(raises);
  layout.hidePanel(newer);
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("closed", 0, 0, 0, 0, 0);
});

it("cuts the page under a panel only once the panel has its content", async () => {
  const layout = await import("../tab-layout.svelte");
  await layout.init();
  let loading = true;
  const panel = {
    isConnected: true,
    getBoundingClientRect: () => ({ left: 900, top: 61, width: 364, height: 200 }),
    querySelector: () => (loading ? {} : null),
  } as unknown as HTMLElement;
  host.panelOverlaySet.mockClear();
  const owner = {};
  layout.showPanel(owner, panel);
  await tick();
  expect(host.panelOverlaySet).not.toHaveBeenCalled();
  loading = false;
  layout.showPanel(owner, panel);
  await tick();
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("solid", 900, 61, 364, 200, 0);
  layout.hidePanel(owner);
});

it("cuts the page for a panel only after a frame has painted it", async () => {
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal("requestAnimationFrame", (step: FrameRequestCallback) => frames.push(step));
  vi.stubGlobal("cancelAnimationFrame", () => {});
  const layout = await import("../tab-layout.svelte");
  await layout.init();
  const panel = {
    isConnected: true,
    getBoundingClientRect: () => ({ left: 900, top: 61, width: 364, height: 200 }),
  } as unknown as HTMLElement;
  host.panelOverlaySet.mockClear();
  const owner = {};
  layout.showPanel(owner, panel);
  await tick();
  frames.shift()?.(0);
  expect(host.panelOverlaySet).not.toHaveBeenCalled();
  frames.shift()?.(16);
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("solid", 900, 61, 364, 200, 0);
  layout.hidePanel(owner);

  // A panel that takes over between the two frames waits for its own.
  const rect = (width: number) =>
    ({
      isConnected: true,
      getBoundingClientRect: () => ({ left: 8, top: 61, width, height: 200 }),
    }) as unknown as HTMLElement;
  host.panelOverlaySet.mockClear();
  frames.length = 0;
  layout.showPanel(owner, rect(300));
  await tick();
  frames.shift()?.(32);
  const other = {};
  layout.showPanel(other, rect(310));
  await tick();
  frames.shift()?.(48);
  expect(host.panelOverlaySet).not.toHaveBeenCalled();
  frames.shift()?.(64);
  frames.shift()?.(80);
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("solid", 8, 61, 310, 200, 0);
  layout.hidePanel(other);
  vi.unstubAllGlobals();
});

it("restores a waiting request when the foreground menu closes, unless withdrawn", async () => {
  const layout = await import("../tab-layout.svelte");
  await layout.init();
  const request = {},
    menu = {};
  const rect = (width: number) =>
    ({
      isConnected: true,
      getBoundingClientRect: () => ({ left: 8, top: 60, width, height: 110 }),
    }) as unknown as HTMLElement;
  layout.showRequestPanel(request, rect(364));
  layout.showPanel(menu, rect(310));
  await tick();
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("solid", 8, 60, 310, 110, 0);
  layout.hidePanel(menu);
  await tick();
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("solid", 8, 60, 364, 110, 0);
  layout.showPanel(menu, rect(310));
  layout.hidePanel(request);
  layout.hidePanel(menu);
  await tick();
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("closed", 0, 0, 0, 0, 0);
});

it("draws one surface at a time: a request waits unseen or closes", async () => {
  const layout = await import("../tab-layout.svelte");
  const covered = new Map<HTMLElement, boolean>();
  const surface = () => {
    const element = {
      isConnected: true,
      getBoundingClientRect: () => ({ left: 8, top: 60, width: 300, height: 110 }),
      toggleAttribute: (_: string, on: boolean) => covered.set(element, on),
    } as unknown as HTMLElement;
    return element;
  };
  const offer = surface();
  const panel = {};
  layout.showRequestPanel({}, offer);
  expect(covered.get(offer)).toBe(false);
  layout.showPanel(panel, surface());
  expect(covered.get(offer)).toBe(true);
  layout.hidePanel(panel);
  expect(covered.get(offer)).toBe(false);

  const fill = surface();
  const close = vi.fn();
  layout.showRequestPanel({}, fill, close);
  expect(close).not.toHaveBeenCalled();
  layout.showPanel(panel, surface());
  expect(close).toHaveBeenCalled();

  const late = surface();
  layout.showRequestPanel({}, late);
  expect(covered.get(late)).toBe(true);
});

it("follows a raised panel when the window's width moves it", async () => {
  const observed: (() => void)[] = [];
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        observed.push(callback);
      }
      observe() {}
      disconnect() {}
    },
  );
  const layout = await import("../tab-layout.svelte");
  await layout.init();
  layout.attach({
    isConnected: true,
    getBoundingClientRect: () => ({ bottom: 40 }),
    querySelector: () => null,
  } as unknown as HTMLElement);
  let left = 900;
  layout.showPanel({}, {
    isConnected: true,
    getBoundingClientRect: () => ({ left, top: 60, width: 310, height: 200 }),
  } as unknown as HTMLElement);
  await tick();
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("solid", 900, 60, 310, 200, 0);
  left = 500;
  observed.forEach((callback) => callback());
  expect(host.panelOverlaySet).toHaveBeenLastCalledWith("solid", 500, 60, 310, 200, 0);
  vi.unstubAllGlobals();
});

it("measures the band it is attached to, and lets a retired one go", async () => {
  host.values["ui.tab-layout"] = "horizontal";
  const layout = await import("../tab-layout.svelte");
  await layout.init();
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(true, 56, null, false);

  const band = {
    isConnected: true,
    getBoundingClientRect: () => ({ bottom: 74 }),
    querySelector: () => ({ getBoundingClientRect: () => ({ top: 4, height: 36 }) }),
  } as unknown as HTMLElement;
  layout.attach(band);
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(true, 74, 22, false);

  // A newer band replaced this one; releasing the stale element must not
  // unbind the live measurements.
  const next = {
    isConnected: true,
    getBoundingClientRect: () => ({ bottom: 78 }),
    querySelector: () => ({ getBoundingClientRect: () => ({ top: 4, height: 41 }) }),
  } as unknown as HTMLElement;
  layout.attach(next);
  layout.detach(band);
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(true, 78, 24.5, false);
});

it("restates the caption's row when only its place in the band moved", async () => {
  const observed: (() => void)[] = [];
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: () => void) {
        observed.push(callback);
      }
      observe() {}
      disconnect() {}
    },
  );
  const layout = await import("../tab-layout.svelte");
  await layout.init();
  let row: { top: number; height: number } | null = { top: 6, height: 34 };
  const band = {
    isConnected: true,
    getBoundingClientRect: () => ({ bottom: 40 }),
    querySelector: () => row && { getBoundingClientRect: () => row },
  } as unknown as HTMLElement;
  layout.attach(band);
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(false, 40, 23, false);
  const sent = host.tabLayoutSet.mock.calls.length;

  // Nothing moved, so nothing is said again: the caption must not be laid out
  // for every resize of the window.
  observed.forEach((callback) => callback());
  expect(host.tabLayoutSet).toHaveBeenCalledTimes(sent);

  row = { top: 9, height: 39 };
  observed.forEach((callback) => callback());
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(false, 40, 28.5, false);

  // A row that cannot be measured is not a place to send native.
  row = null;
  observed.forEach((callback) => callback());
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(false, 40, null, false);
  row = { top: 9, height: Number.NaN };
  observed.forEach((callback) => callback());
  expect(host.tabLayoutSet).toHaveBeenLastCalledWith(false, 40, null, false);
  vi.unstubAllGlobals();
});
