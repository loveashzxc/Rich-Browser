import { beforeEach, expect, it, vi } from "vitest";
const host = vi.hoisted(() => ({
  page: null as string | null,
  open: vi.fn(),
  stop: vi.fn(),
  listener: null as ((event: { payload: string }) => void) | null,
  listen: vi.fn(),
}));
vi.mock("$domain/surface", () => ({ surface: { currentPage: () => host.page, open: host.open } }));
vi.mock("$shared/ipc/native-events", () => ({ events: { uiCommand: { listen: host.listen } } }));
beforeEach(() => {
  vi.resetModules();
  vi.resetAllMocks();
  host.page = null;
  host.listener = null;
  host.listen.mockImplementation((listener: typeof host.listener) => {
    host.listener = listener;
    return Promise.resolve(host.stop);
  });
});
it("opens a floating panel at once; the same invoker again closes it", async () => {
  const tools = await import("../tools.svelte");
  const first = tools.init();
  expect(tools.init()).toBe(first);
  await first;
  tools.open("notes");
  expect(tools.activeTool()).toBe("notes");
  expect(tools.activePanel()).toBe("notes");
  tools.open("notes");
  expect(tools.activePanel()).toBeNull();
  tools.dispose();
  expect(host.stop).toHaveBeenCalledOnce();
});
it("keeps the anchor when switching panels from the profile, and stores the invoker", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  const button = { isConnected: true } as unknown as HTMLElement;
  tools.open("openTabs", button);
  expect(tools.activePanel()).toBe("openTabs");
  expect(tools.activeTool()).toBeNull();
  expect(tools.panelAnchor()).toBe(button);
  tools.open("history");
  expect(tools.activePanel()).toBe("history");
  expect(tools.panelAnchor()).toBe(button);
  tools.close();
  expect(tools.panelAnchor()).toBeNull();
  tools.dispose();
});
it("explicit close invalidates a queued tool before browser return settles", async () => {
  const tools = await import("../tools.svelte");
  await tools.init();
  host.page = "settings";
  tools.open("notes");
  tools.close();
  host.page = null;
  host.listener?.({ payload: "browser.return" });
  expect(tools.activeTool()).toBeNull();
  tools.dispose();
});
it("releases a subscription that resolves after disposal", async () => {
  let finish!: (stop: () => void) => void;
  host.listen.mockImplementation(
    () =>
      new Promise((resolve) => {
        finish = resolve;
      }),
  );
  const tools = await import("../tools.svelte");
  const pending = tools.init();
  tools.dispose();
  finish(host.stop);
  await pending;
  expect(host.stop).toHaveBeenCalledOnce();
});
