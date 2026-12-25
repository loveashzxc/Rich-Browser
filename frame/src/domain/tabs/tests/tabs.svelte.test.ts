import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ItemsState, TabView } from "$shared/ipc/bindings";
import { spaceFixture } from "$shared/testing/fixtures";

const harness = vi.hoisted(() => {
  const order: string[] = [];
  const listeners: {
    restore?: (event: { payload: ItemsState }) => void;
    items?: (event: { payload: ItemsState }) => void;
    tab?: (event: { payload: TabView }) => void;
    presentation?: (event: { payload: { tab: TabView; active: string | null } }) => void;
  } = {};
  const stops = [vi.fn(), vi.fn(), vi.fn(), vi.fn()];

  return {
    order,
    listeners,
    stops,
    flushSync: vi.fn((callback: () => void) => callback()),
    tabsBootstrap: vi.fn(async () => {
      order.push("bootstrap");
    }),
  };
});

vi.mock("svelte", () => ({ flushSync: harness.flushSync }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: harness.tabsBootstrap,
    tabsOpen: vi.fn(),
    tabsActivate: vi.fn(),
    tabsClose: vi.fn(),
    tabsNavigate: vi.fn(),
    tabsReload: vi.fn(),
    tabsBack: vi.fn(),
    tabsForward: vi.fn(),
    tabsSplit: vi.fn(),
    sidebarSetHidden: async () => {},
    surfaceRimSet: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: vi.fn(),
    tabDragOver: vi.fn(),
    tabDrop: vi.fn(),
    tabMenuPopup: vi.fn(),
  });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    itemsChanged: {
      listen: vi.fn((listener: (event: { payload: ItemsState }) => void) => {
        harness.order.push("items");
        harness.listeners.items = listener;
        return Promise.resolve(harness.stops[0]);
      }),
    },
    tabChanged: {
      listen: vi.fn((listener: (event: { payload: TabView }) => void) => {
        harness.order.push("tab");
        harness.listeners.tab = listener;
        return Promise.resolve(harness.stops[1]);
      }),
    },
    browserReturn: {
      listen: vi.fn((listener: (event: { payload: ItemsState }) => void) => {
        harness.order.push("restore");
        harness.listeners.restore = listener;
        return Promise.resolve(harness.stops[3]);
      }),
    },
    presentationTab: {
      listen: vi.fn(
        (listener: (event: { payload: { tab: TabView; active: string | null } }) => void) => {
          harness.order.push("presentation");
          harness.listeners.presentation = listener;
          return Promise.resolve(harness.stops[2]);
        },
      ),
    },
  },
}));

function revision(value: number): string {
  return value.toString(16).padStart(32, "0");
}

function tab(id: string, value: number, title = `Tab ${id}`): TabView {
  return {
    id,
    projection_revision: revision(value),
    title,
    url: `https://${id}.example/`,
    loading: false,
    can_go_back: false,
    can_go_forward: false,
    icon: null,
  };
}

describe("Svelte tab state lifecycle", () => {
  beforeEach(() => {
    vi.resetModules();
    harness.order.length = 0;
    delete harness.listeners.items;
    delete harness.listeners.tab;
    delete harness.listeners.presentation;
    harness.flushSync.mockClear();
    harness.tabsBootstrap.mockClear();
    for (const stop of harness.stops) stop.mockClear();
  });

  it("installs every scoped projection listener before bootstrap and only once", async () => {
    const state = await import("../tabs.svelte");
    const first = state.init();
    const second = state.init();

    expect(first).toBe(second);
    expect(harness.order).toEqual(["items", "tab", "restore", "presentation"]);

    await first;
    expect(harness.order).toEqual(["items", "tab", "restore", "presentation", "bootstrap"]);

    state.dispose();
    state.dispose();
    expect(harness.stops.map((stop) => stop.mock.calls.length)).toEqual([1, 1, 1, 1]);
  });

  it("offers no close on the window's one empty new tab", async () => {
    const state = await import("../tabs.svelte");
    await state.init();
    const snapshot = (value: number, tabs: TabView[]): ItemsState => ({
      projection_revision: revision(value),
      profile: { id: "profile-a", name: "Personal", kind: "default" },
      spaces: [spaceFixture("space-a", "Main")],
      active_space_id: "space-a",
      nodes: [],
      tabs,
      active: tabs[0]?.id ?? null,
      split_group: null,
    });
    const empty = { ...tab("fresh", 1), url: null };
    harness.listeners.items?.({ payload: snapshot(2, [empty]) });
    expect(state.loneNewTab("fresh")).toBe(true);
    harness.listeners.items?.({ payload: snapshot(3, [tab("fresh", 3)]) });
    expect(state.loneNewTab("fresh")).toBe(false);
    harness.listeners.items?.({ payload: snapshot(4, [empty, tab("page", 4)]) });
    expect(state.loneNewTab("fresh")).toBe(false);
    state.dispose();
  });

  it("hands the address of the tab a menu was opened on to its command once", async () => {
    const state = await import("../tabs.svelte");
    await state.init();
    expect(state.takeMenuTargetUrl()).toBeNull();

    harness.listeners.items?.({
      payload: {
        projection_revision: revision(2),
        profile: { id: "profile-a", name: "Personal", kind: "default" },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: [],
        tabs: [tab("a", 2), tab("b", 2)],
        active: "a",
        split_group: null,
      },
    });
    state.openTabMenu("b", 10, 20);

    expect(state.takeMenuTargetUrl()).toBe("https://b.example/");
    expect(state.takeMenuTargetUrl()).toBeNull();
    state.dispose();
  });

  it.each([
    ["horizontal", true],
    ["vertical", false],
  ])("tells a tab's menu which way the tabs run when they are %s", async (layout, horizontal) => {
    vi.doMock("$domain/preferences", () => ({ preferences: { value: () => layout } }));
    const state = await import("../tabs.svelte");
    const { commands } = await import("$shared/ipc/bindings");
    vi.doUnmock("$domain/preferences");
    state.openTabMenu("a", 10, 20);
    expect(commands.tabMenuPopup).toHaveBeenLastCalledWith(
      "a",
      10,
      20,
      expect.objectContaining({ horizontal }),
    );
  });

  it("offers sleep only out of sight, and repeats only where there are some", async () => {
    const state = await import("../tabs.svelte");
    const { commands } = await import("$shared/ipc/bindings");
    await state.init();
    harness.listeners.items?.({
      payload: {
        projection_revision: revision(2),
        profile: { id: "profile-a", name: "Personal", kind: "default" },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: ["a", "b", "c", "pin"].map((id) => ({
          id,
          parent_id: null,
          section: id === "pin" ? "pinned" : "today",
          kind: { type: "tab", tab_id: id },
        })),
        tabs: [
          tab("a", 2),
          tab("b", 2),
          { ...tab("c", 2), url: tab("b", 2).url },
          { ...tab("pin", 2), url: tab("a", 2).url },
        ],
        active: "a",
        split_group: null,
      },
    });
    const told = (id: string) => {
      state.openTabMenu(id, 10, 20);
      const { can_sleep, repeats } = vi.mocked(commands.tabMenuPopup).mock.lastCall![3];
      return { can_sleep, repeats };
    };
    // Closing repeats never touches a pinned tab, so it does not count as one.
    expect(told("a")).toEqual({ can_sleep: false, repeats: false });
    expect(told("b")).toEqual({ can_sleep: true, repeats: true });
    expect(told("pin").can_sleep).toBe(false);
    state.dispose();
  });

  it("offers only folders in the tab's own section, excluding its current folder", async () => {
    const state = await import("../tabs.svelte");
    const { commands } = await import("$shared/ipc/bindings");
    await state.init();

    harness.listeners.items?.({
      payload: {
        projection_revision: revision(2),
        profile: { id: "profile-a", name: "Personal", kind: "default" },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: [
          {
            id: "current",
            parent_id: null,
            section: "today",
            kind: { type: "folder", name: "Study", collapsed: false },
          },
          { id: "a", parent_id: "current", section: "today", kind: { type: "tab", tab_id: "a" } },
          {
            id: "other",
            parent_id: null,
            section: "today",
            kind: { type: "folder", name: "Archive", collapsed: false },
          },
          {
            id: "pinned",
            parent_id: null,
            section: "pinned",
            kind: { type: "folder", name: "Pinned", collapsed: false },
          },
        ],
        tabs: [tab("a", 2)],
        active: "a",
        split_group: null,
      },
    });
    state.openTabMenu("a", 10, 20);

    expect(commands.tabMenuPopup).toHaveBeenLastCalledWith(
      "a",
      10,
      20,
      expect.objectContaining({
        folder_actions: true,
        inside_folder: true,
        folders: [{ id: "other", name: "Archive" }],
      }),
    );
  });

  it("copies only captured selected links, in order, and cannot replay the selection", async () => {
    const state = await import("../tabs.svelte");
    await state.init();
    harness.listeners.items?.({
      payload: {
        projection_revision: revision(2),
        profile: { id: "profile-a", name: "Personal", kind: "default" },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: ["a", "b", "c"].map((id) => ({
          id,
          parent_id: null,
          section: "today",
          kind: { type: "tab", tab_id: id },
        })),
        tabs: [tab("a", 2), tab("b", 2), tab("c", 2)],
        active: "a",
        split_group: null,
      },
    });
    const write = vi.fn(async (_text: string) => {});
    vi.stubGlobal("navigator", { clipboard: { writeText: write } });
    try {
      state.openSelectionMenu("c", 10, 20, ["c", "a"]);
      expect(await state.copyMenuSelectionLinks()).toBe(true);
      expect(write).toHaveBeenCalledExactlyOnceWith("https://c.example/\nhttps://a.example/");
      expect(await state.copyMenuSelectionLinks()).toBe(false);
      expect(write).toHaveBeenCalledTimes(1);
    } finally {
      vi.unstubAllGlobals();
    }
  });

  it("publishes presentation state inside the synchronous Svelte flush", async () => {
    const state = await import("../tabs.svelte");
    await state.init();

    const first = tab("a", 1);
    harness.listeners.items?.({
      payload: {
        projection_revision: revision(2),
        profile: {
          id: "profile-a",
          name: "Personal",
          kind: "default",
        },
        spaces: [spaceFixture("space-a", "Main")],
        active_space_id: "space-a",
        nodes: [
          {
            id: "a",
            parent_id: null,
            section: "today",
            kind: { type: "tab", tab_id: "a" },
          },
        ],
        tabs: [first],
        active: "a",
        split_group: null,
      },
    });

    const presented = tab("a", 3, "Committed");
    harness.listeners.presentation?.({ payload: { tab: presented, active: null } });

    expect(harness.flushSync).toHaveBeenCalledOnce();
    expect(state.tabs()[0]).toBe(presented);
    expect(state.activeId()).toBeNull();

    state.dispose();
  });
});
