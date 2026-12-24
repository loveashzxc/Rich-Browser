import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import "$styles/global.css";
import type { ItemsState, SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import TabList from "../components/TabList.svelte";
import SidebarBody from "../components/SidebarBody.svelte";
import { sidebarTree } from "../lib/sidebar-model";

const native = vi.hoisted(() => ({
  activate: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  close: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  essential: vi.fn(async (_id: string, _essential: boolean, _before: string | null) => ({
    accepted: true,
    operation_id: null,
  })),
  mute: vi.fn(async (_id: string, _muted: boolean) => ({ accepted: true, operation_id: null })),
  move: vi.fn(async (_id: string, _space: string) => ({ accepted: true, operation_id: null })),
  folder: vi.fn(async () => ({ accepted: true, operation_id: null })),
  menu: vi.fn(async () => true),
  folderMenu: vi.fn(async () => true),
  split: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  toggle: vi.fn(async (_active: string, _other: string) => ({
    accepted: true,
    operation_id: null,
  })),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsActivate: native.activate,
    tabsClose: native.close,
    tabsSetEssential: native.essential,
    tabsFolder: native.folder,
    tabMenuPopup: native.menu,
    tabFolderMenuPopup: native.folderMenu,
    tabsSplit: native.split,
    tabsToggleClickedSplit: native.toggle,
    tabSetMuted: native.mute,
    spacesMoveTab: native.move,
    tabDragOver: async () => {},
    swipeRegion: async () => false,
  });
});

afterEach(() => {
  tabs.dispose();
  uiCommands.dispose();
  vi.clearAllMocks();
});

let sequence = 1000;
const open = ["a", "b", "c", "d"].map((id) =>
  tabFixture({
    id,
    title: `Tab ${id}`,
    ...(id === "a" || id === "b"
      ? { audio: { muted: false, can_mute: true, volume: 100, volume_refused: false } }
      : {}),
  }),
);

async function list(
  options: {
    section?: "today" | "pinned";
    nodes?: SidebarNodeView[];
    all?: TabView[];
    split?: string[];
    splitting?: boolean;
    standalone?: boolean;
  } = {},
) {
  await page.viewport(300, 500);
  await tabs.init();
  const section = options.section ?? "today";
  const all = (options.all ?? open).map((tab) => ({
    ...tab,
    projection_revision: revision(++sequence),
  }));
  const nodes: SidebarNodeView[] =
    options.nodes ??
    all.map((tab) => ({
      id: tab.id,
      parent_id: null,
      section,
      kind: { type: "tab", tab_id: tab.id },
    }));
  const snapshot: ItemsState = {
    projection_revision: revision(++sequence),
    profile: null,
    spaces: [spaceFixture("home", "Home"), spaceFixture("work", "Work")],
    active_space_id: "home",
    nodes,
    tabs: all,
    active: "a",
    split_group: options.split ? { members: options.split } : null,
  };
  flushSync(() => emitNativeEvent("itemsChanged", snapshot));
  const tree = sidebarTree(nodes, all);
  const props = {
    entries: tree[section],
    section,
    label: "Open tabs",
    splitting: options.splitting ?? false,
    onSelect: tabs.activate,
  };
  const sideProps = {
    pinned: tree.pinned,
    today: tree.today,
    splitting: props.splitting,
    onSelect: props.onSelect,
  };
  const tabList = options.standalone ? await render(TabList, props) : null;
  const sidebar = options.standalone ? null : await render(SidebarBody, sideProps);
  const screen = (tabList ?? sidebar)!;
  const row = (id: string) =>
    screen.container.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`)!;
  const button = (id: string) => row(id).querySelector<HTMLButtonElement>(".tab-open")!;
  const click = (id: string, modifiers: MouseEventInit = {}) => {
    button(id).dispatchEvent(new MouseEvent("click", { bubbles: true, ...modifiers }));
    flushSync();
  };
  const selected = () =>
    [...screen.container.querySelectorAll<HTMLElement>('[data-multi-selected="true"]')].map(
      (element) => element.dataset.zephiumTabId,
    );
  const publish = (overrides: Partial<ItemsState>) => {
    const changed = overrides.tabs?.map((tab) => ({
      ...tab,
      projection_revision: revision(++sequence),
    }));
    flushSync(() =>
      emitNativeEvent("itemsChanged", {
        ...snapshot,
        ...overrides,
        ...(changed ? { tabs: changed } : {}),
        projection_revision: revision(++sequence),
      }),
    );
  };
  const publishNodes = async (changed: SidebarNodeView[]) => {
    publish({ nodes: changed });
    const updated = sidebarTree(changed, tabs.tabs());
    await tabList?.rerender({ ...props, entries: updated[section] });
    await sidebar?.rerender({ ...sideProps, pinned: updated.pinned, today: updated.today });
  };
  return { screen, row, button, click, selected, publish, publishNodes, snapshot };
}

test("sidebar context menu uses the visible selected order and never includes other tabs", async () => {
  const { click, button } = await list();
  click("c", { ctrlKey: true });
  button("c").dispatchEvent(
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: 24,
      clientY: 41,
    }),
  );
  expect(native.menu).toHaveBeenLastCalledWith(
    "c",
    24,
    41,
    expect.objectContaining({ selection: ["a", "c"], folder_actions: true }),
  );
  button("d").dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
  expect(native.menu).toHaveBeenLastCalledWith(
    "d",
    0,
    0,
    expect.objectContaining({ selection: [] }),
  );
  expect(native.activate).not.toHaveBeenCalled();
});

test("Ctrl-click includes the active tab, toggles, and never activates on Windows", async () => {
  const { click, selected, screen, button } = await list();
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(screen.container.querySelector(".tab-open[aria-pressed]")).toBeNull();
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["a", "b"]);
  expect(button("a").getAttribute("aria-current")).toBe("page");
  expect(button("a").getAttribute("aria-pressed")).toBe("true");
  expect(button("b").getAttribute("aria-pressed")).toBe("true");
  expect(button("c").getAttribute("aria-pressed")).toBe("false");
  expect(screen.container.textContent).toContain("2 tabs selected");
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["a"]);
  expect(screen.container.querySelector(".tab-open[aria-pressed]")).toBeNull();
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(native.activate).not.toHaveBeenCalled();
});

test("Meta-click does not toggle on Windows", async () => {
  const { click, selected } = await list();
  click("b", { metaKey: true });
  expect(selected()).toEqual([]);
  expect(native.activate).toHaveBeenCalledExactlyOnceWith("b");
});

test("Ctrl-click seeds the active tab only when it has a selectable row", async () => {
  const nodes: SidebarNodeView[] = open.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id === "a" ? "favorites" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  const { click, selected, screen } = await list({ nodes });
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["b"]);
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  click("c", { ctrlKey: true });
  expect(selected()).toEqual(["b", "c"]);
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["b"], ["c"]]);
});

test("lists without selection retain activation for modifier clicks", async () => {
  const { click, selected, screen } = await list({ standalone: true });
  click("b", { ctrlKey: true });
  click("c", { shiftKey: true });
  expect(selected()).toEqual([]);
  expect(screen.container.querySelector(".tab-open[aria-pressed]")).toBeNull();
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(native.activate.mock.calls).toEqual([["b"], ["c"]]);
});

test("Shift ranges use the last plain or toggled anchor; a plain click clears and activates", async () => {
  const { click, selected, screen } = await list();
  click("b");
  click("d", { shiftKey: true });
  expect(selected()).toEqual(["b", "c", "d"]);
  expect(native.activate).toHaveBeenCalledExactlyOnceWith("b");
  click("c", { shiftKey: true });
  expect(selected()).toEqual(["b", "c"]);
  click("a");
  expect(selected()).toEqual([]);
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  expect(native.activate).toHaveBeenLastCalledWith("a");
});

test("Escape clears selection even when the sidebar has lost focus", async () => {
  const { click, selected } = await list();
  click("b", { ctrlKey: true });
  const composing = new KeyboardEvent("keydown", {
    key: "Escape",
    keyCode: 229,
    bubbles: true,
    cancelable: true,
  });
  window.dispatchEvent(composing);
  flushSync();
  expect(composing.defaultPrevented).toBe(false);
  expect(selected()).toEqual(["a", "b"]);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  flushSync();
  expect(selected()).toEqual([]);
});

test("Shift ranges span pinned and ordinary rows in both directions", async () => {
  const nodes: SidebarNodeView[] = ["a", "b", "c", "d"].map((id, index) => ({
    id,
    parent_id: null,
    section: index < 2 ? "pinned" : "today",
    kind: { type: "tab", tab_id: id },
  }));
  const { click, selected } = await list({ nodes });
  click("b");
  click("d", { shiftKey: true });
  expect(selected()).toEqual(["b", "c", "d"]);
  click("c");
  click("a", { shiftKey: true });
  expect(selected()).toEqual(["a", "b", "c"]);
});

test("Escape dismisses the open space panel before clearing the tab selection", async () => {
  const { click, selected, screen } = await list();
  click("b", { ctrlKey: true });
  const chip = screen.getByRole("button", { name: "Spaces — Home" });
  (chip.element() as HTMLButtonElement).click();
  await expect.element(chip).toHaveAttribute("aria-expanded", "true");
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
  );
  flushSync();
  await expect.element(chip).toHaveAttribute("aria-expanded", "false");
  expect(selected()).toEqual(["a", "b"]);
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }),
  );
  flushSync();
  expect(selected()).toEqual([]);
});

test("Close settles a command for every selected ID", async () => {
  const { click, screen } = await list();
  click("c", { shiftKey: true });
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["a"], ["b"], ["c"]]);
  expect(native.activate).not.toHaveBeenCalled();
});

test("Close skips pinned rows while Ctrl-click can seed across sections", async () => {
  const nodes: SidebarNodeView[] = open.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id === "a" ? "pinned" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  const { click, selected, screen } = await list({ nodes });
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["a", "b"]);
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["b"]]);
});

test("Close is disabled when every selected row is pinned", async () => {
  const { click, screen } = await list({ section: "pinned" });
  click("b", { ctrlKey: true });
  await expect.element(screen.getByRole("button", { name: "Close selected tabs" })).toBeDisabled();
  expect(native.close).not.toHaveBeenCalled();
});

test("Essentials and Mute use only eligible targets and Unmute follows the projection", async () => {
  const { click, screen, publish, snapshot } = await list();
  click("c", { shiftKey: true });
  await screen.getByRole("button", { name: "Add to Essentials" }).click();
  await expect
    .poll(() => native.essential.mock.calls)
    .toEqual([
      ["a", true, null],
      ["b", true, null],
      ["c", true, null],
    ]);
  await screen.getByRole("button", { name: "Mute selected tabs" }).click();
  await expect
    .poll(() => native.mute.mock.calls)
    .toEqual([
      ["a", true],
      ["b", true],
    ]);
  publish({
    tabs: snapshot.tabs.map((tab) =>
      tab.audio ? { ...tab, audio: { ...tab.audio, muted: true } } : tab,
    ),
  });
  await screen.getByRole("button", { name: "Unmute selected tabs" }).click();
  await expect
    .poll(() => native.mute.mock.calls.slice(2))
    .toEqual([
      ["a", false],
      ["b", false],
    ]);
});

test("Move to space sends every selected ID to the chosen space", async () => {
  const { click, screen } = await list();
  click("b", { ctrlKey: true });
  const picker = screen
    .getByRole("combobox", { name: "Move to Space" })
    .element() as HTMLSelectElement;
  expect([...picker.options].map((option) => option.value)).toEqual(["", "work"]);
  picker.value = "work";
  picker.dispatchEvent(new Event("change", { bubbles: true }));
  await expect
    .poll(() => native.move.mock.calls)
    .toEqual([
      ["a", "work"],
      ["b", "work"],
    ]);
});

test.each([true, false])(
  "bulk mute keeps muted=%s through synchronous projections",
  async (muted) => {
    const { click, screen, publish, snapshot } = await list();
    click("b", { ctrlKey: true });
    const all = snapshot.tabs.map((tab) =>
      tab.audio ? { ...tab, audio: { ...tab.audio, muted: tab.id === "a" ? !muted : true } } : tab,
    );
    publish({ tabs: all });
    native.mute.mockImplementationOnce(async (id, value) => {
      publish({
        tabs: all.map((tab) =>
          tab.id === id && tab.audio ? { ...tab, audio: { ...tab.audio, muted: value } } : tab,
        ),
      });
      return { accepted: true, operation_id: null };
    });
    await screen
      .getByRole("button", { name: muted ? "Mute selected tabs" : "Unmute selected tabs" })
      .click();
    expect(native.mute.mock.calls).toEqual([
      ["a", muted],
      ["b", muted],
    ]);
  },
);

test.each([true, false])(
  "bulk Essentials keeps essential=%s through synchronous projections",
  async (essential) => {
    const { click, screen, publish, snapshot } = await list();
    click("b", { ctrlKey: true });
    const nodes = snapshot.nodes.map((node) => ({
      ...node,
      section: node.id === "a" && essential ? ("today" as const) : ("favorites" as const),
    }));
    publish({ nodes });
    native.essential.mockImplementationOnce(async (id, value) => {
      publish({
        nodes: nodes.map((node) =>
          node.kind.type === "tab" && node.kind.tab_id === id
            ? { ...node, section: value ? "favorites" : "today" }
            : node,
        ),
      });
      return { accepted: true, operation_id: null };
    });
    await screen
      .getByRole("button", { name: essential ? "Add to Essentials" : "Remove from Essentials" })
      .click();
    expect(native.essential.mock.calls).toEqual([
      ["a", essential, null],
      ["b", essential, null],
    ]);
  },
);

test("projection removal prunes selection, and switching space clears it even with shared IDs", async () => {
  const { click, selected, screen, publish, snapshot } = await list();
  click("c", { shiftKey: true });
  publish({ tabs: snapshot.tabs.filter((tab) => tab.id !== "b") });
  expect(screen.container.textContent).toContain("2 tabs selected");
  publish({ tabs: snapshot.tabs.filter((tab) => tab.id === "a") });
  expect(screen.container.querySelector(".selection-bar")).toBeNull();
  publish({ active_space_id: "work" });
  expect(selected()).toEqual([]);
});

test("a mixed pinned/open split leaves both rows in their original lists", async () => {
  const nodes: SidebarNodeView[] = ["a", "b", "c", "d"].map((id) => ({
    id,
    parent_id: null,
    section: id === "a" ? "pinned" : "today",
    kind: { type: "tab", tab_id: id },
  }));
  const { screen, row } = await list({ nodes, split: ["b", "a"] });
  expect(
    [...screen.container.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")].map(
      (element) => element.dataset.zephiumTabId,
    ),
  ).toEqual(["a", "b", "c", "d"]);
  expect(row("a").closest("nav")?.getAttribute("aria-label")).toBe("Pinned tabs");
  expect(row("b").closest("nav")?.getAttribute("aria-label")).toBe("Open tabs");
  expect(row("a").dataset.splitMark).toBe("detached");
  expect(row("b").dataset.splitMark).toBe("detached");
  const marks = screen.getByRole("button", { name: "Actions for the pages side by side" });
  // The pinned tab is its mark alone here, and wears a sign.
  expect(row("a").querySelector(".split-badge")).not.toBeNull();
  await marks.click();
  expect(native.menu).toHaveBeenCalledExactlyOnceWith(
    "b",
    expect.any(Number),
    expect.any(Number),
    expect.objectContaining({ split_only: true, selection: ["b", "a"] }),
  );
});

function splitAcrossFolders(): SidebarNodeView[] {
  return [
    {
      id: "team",
      parent_id: null,
      section: "today",
      kind: {
        type: "folder",
        name: "Team research and project notes",
        collapsed: true,
        appearance: { color: "green", show_title: true },
      },
    },
    { id: "a", parent_id: "team", section: "today", kind: { type: "tab", tab_id: "a" } },
    { id: "b", parent_id: "team", section: "today", kind: { type: "tab", tab_id: "b" } },
    {
      id: "archive",
      parent_id: null,
      section: "today",
      kind: {
        type: "folder",
        name: "Archive",
        collapsed: true,
        appearance: { color: "purple", show_title: true },
      },
    },
    { id: "c", parent_id: "archive", section: "today", kind: { type: "tab", tab_id: "c" } },
    { id: "d", parent_id: "archive", section: "today", kind: { type: "tab", tab_id: "d" } },
  ];
}

test("folded folders preserve only the active and partner paths across two folders", async () => {
  const nodes = splitAcrossFolders();
  const { screen, row, publishNodes } = await list({ nodes, split: ["c", "a"] });
  for (const id of ["a", "c"]) {
    const member = row(id);
    expect(member.dataset.splitMark).toBe("detached");
    expect(member.dataset.cover).toBe("end");
    expect(member.dataset.pane).toBe(id === "c" ? "0" : "1");
    expect(member.querySelectorAll("[data-zephium-tab-label]")).toHaveLength(1);
    expect(member.getClientRects().length).toBe(1);
    expect(screen.container.querySelectorAll('[data-zephium-tab-id="' + id + '"]')).toHaveLength(1);
  }
  expect(row("b").getClientRects().length).toBe(0);
  expect(row("d").getClientRects().length).toBe(0);
  const folder = screen.getByRole("button", { name: /Team research.*2/ });
  await expect.element(folder).toHaveAttribute("aria-expanded", "false");
  await folder.click();
  expect(native.folder).toHaveBeenLastCalledWith({
    action: "set_collapsed",
    folder: "team",
    collapsed: false,
  });
  await expect.element(folder).toHaveAttribute("aria-expanded", "false");
  const previous = row("a");
  await publishNodes(
    nodes.map((node) =>
      node.id === "team" && node.kind.type === "folder"
        ? { ...node, kind: { ...node.kind, collapsed: false } }
        : node,
    ),
  );
  await expect
    .element(screen.getByRole("button", { name: "Team research and project notes" }))
    .toHaveAttribute("aria-expanded", "true");
  expect(row("a")).toBe(previous);
  expect(row("a").nextElementSibling).toBe(row("b"));
  expect(row("b").getClientRects().length).toBe(1);
  expect(row("d").getClientRects().length).toBe(0);
});

test("pinned rows and split members support selection in displayed order", async () => {
  const { click, selected, button } = await list({ section: "pinned", split: ["c", "a"] });
  expect(button("c").hasAttribute("aria-pressed")).toBe(false);
  click("c", { shiftKey: true });
  expect(selected()).toEqual(["a", "b", "c"]);
  expect(button("c").getAttribute("aria-pressed")).toBe("true");
  expect(button("a").getAttribute("aria-pressed")).toBe("true");
  expect(button("b").getAttribute("aria-pressed")).toBe("true");
  expect(native.activate).not.toHaveBeenCalled();
});

test("collapsing a folder prunes its children from selection and bulk actions", async () => {
  const nodes: SidebarNodeView[] = [
    { id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } },
    {
      id: "folder",
      parent_id: null,
      section: "today",
      kind: { type: "folder", name: "Folder", collapsed: false },
    },
    { id: "b", parent_id: "folder", section: "today", kind: { type: "tab", tab_id: "b" } },
    { id: "c", parent_id: null, section: "today", kind: { type: "tab", tab_id: "c" } },
  ];
  const { click, selected, screen, publishNodes } = await list({ nodes, all: open.slice(0, 3) });
  const folderNodes = (collapsed: boolean): SidebarNodeView[] =>
    nodes.map((node) =>
      node.kind.type === "folder" ? { ...node, kind: { ...node.kind, collapsed } } : node,
    );
  click("c", { shiftKey: true });
  expect(selected()).toEqual(["a", "b", "c"]);
  // Keyboard-activated folder toggle; a pointer click instead clears the selection.
  (screen.getByRole("button", { name: "Folder" }).element() as HTMLButtonElement).click();
  expect(native.folder).toHaveBeenLastCalledWith({
    action: "set_collapsed",
    folder: "folder",
    collapsed: true,
  });
  expect(selected()).toEqual(["a", "b", "c"]);
  await publishNodes(folderNodes(true));
  expect(selected()).toEqual(["a", "c"]);
  expect(screen.container.textContent).toContain("2 tabs selected");
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["a"], ["c"]]);
  click("c", { shiftKey: true });
  expect(selected()).toEqual(["a", "c"]);
  (screen.getByRole("button", { name: /^Folder/ }).element() as HTMLButtonElement).click();
  expect(native.folder).toHaveBeenLastCalledWith({
    action: "set_collapsed",
    folder: "folder",
    collapsed: false,
  });
  await publishNodes(folderNodes(false));
  expect(selected()).toEqual(["a", "c"]);
});

test("a modified pointer gesture cannot start a reorder or swallow selection", async () => {
  const { click, button, selected, screen } = await list();
  const handle = button("b");
  const init = { bubbles: true, pointerId: 1, button: 0, isPrimary: true, ctrlKey: true };
  handle.dispatchEvent(new PointerEvent("pointerdown", { ...init, clientX: 20, clientY: 20 }));
  handle.dispatchEvent(new PointerEvent("pointermove", { ...init, clientX: 20, clientY: 80 }));
  handle.dispatchEvent(new PointerEvent("pointerup", { ...init, clientX: 20, clientY: 80 }));
  click("b", { ctrlKey: true });
  expect(selected()).toEqual(["a", "b"]);
  expect(screen.container.querySelector("[data-lifted]")).toBeNull();
  expect(native.essential).not.toHaveBeenCalled();
});

test("split candidate mode retains activation instead of selecting", async () => {
  const { click, selected } = await list({ splitting: true });
  click("b", { ctrlKey: true });
  expect(selected()).toEqual([]);
  expect(native.activate).toHaveBeenCalledExactlyOnceWith("b");
});

test("Remove from Essentials follows the authoritative section for every selected tab", async () => {
  const { click, screen, publish, snapshot } = await list();
  click("b", { ctrlKey: true });
  publish({ nodes: snapshot.nodes.map((node) => ({ ...node, section: "favorites" })) });
  await screen.getByRole("button", { name: "Remove from Essentials" }).click();
  await expect
    .poll(() => native.essential.mock.calls)
    .toEqual([
      ["a", false, null],
      ["b", false, null],
    ]);
});

test("a rejected close does not prevent closing the other selected tabs", async () => {
  const { notice } = await import("$session/notice.svelte");
  const { click, screen } = await list();
  native.close.mockRejectedValueOnce(new Error("transport"));
  click("b", { ctrlKey: true });
  await screen.getByRole("button", { name: "Close selected tabs" }).click();
  await expect.poll(() => native.close.mock.calls).toEqual([["a"], ["b"]]);
  await expect.poll(() => notice()?.text).toContain("Could not apply an action");
});

test("keyboard separation preserves the rows and restores focus after projection", async () => {
  const { screen, row, button, publish } = await list({ split: ["a", "b"] });
  const a = row("a");
  const b = row("b");
  const separate = screen.getByRole("button", { name: "Actions for the pages side by side" });
  await expect.element(separate).toBeVisible();
  (separate.element() as HTMLButtonElement).focus();
  await userEvent.keyboard("{Enter}");
  expect(native.menu).toHaveBeenCalledOnce();
  expect(native.close).not.toHaveBeenCalled();
  expect(native.activate).not.toHaveBeenCalled();
  expect(row("a").dataset.splitMark).toBe("start");
  const seam = separate.element().getBoundingClientRect();
  const middle = (a.getBoundingClientRect().top + b.getBoundingClientRect().bottom) / 2;
  expect(Math.abs((seam.top + seam.bottom) / 2 - middle)).toBeLessThanOrEqual(1);
  publish({ split_group: null });
  await expect.poll(() => document.activeElement).toBe(button("a"));
  expect(row("a")).toBe(a);
  expect(row("b")).toBe(b);
  expect(row("a").dataset.splitMark).toBeUndefined();
});

test("a larger split keeps one mark and every pane can be focused", async () => {
  const extra = ["e", "f", "g", "h"].map((id) => tabFixture({ id, title: "Tab " + id }));
  const { screen, row, button } = await list({
    all: [...open, ...extra],
    split: ["h", "d", "b", "e", "g", "c", "f", "a"],
  });
  await expect
    .element(screen.getByRole("button", { name: "Actions for the pages side by side" }))
    .toBeVisible();
  expect(
    [...screen.container.querySelectorAll<HTMLElement>("[data-split-mark]")].map(
      (element) => element.dataset.zephiumTabId,
    ),
  ).toEqual(["a", "b", "c", "d", "e", "f", "g", "h"]);
  button("h").focus();
  await userEvent.keyboard("{Enter}");
  expect(native.activate).toHaveBeenCalledWith("h");
  expect(row("h").dataset.splitMark).toBe("end");
});

test("Alt-only clicks split from the active sidebar tab without resetting an existing split", async () => {
  const internal = tabFixture({ id: "internal", content: "settings" });
  const { click, publish, snapshot, selected } = await list({ all: [...open, internal] });
  click("b", { altKey: true });
  expect(native.toggle).toHaveBeenCalledExactlyOnceWith("a", "b");
  expect(native.activate).not.toHaveBeenCalled();

  click("a", { altKey: true });
  click("internal", { altKey: true });
  expect(native.toggle).toHaveBeenCalledTimes(1);

  publish({ ...snapshot, split_group: { members: ["a", "b"] } });
  click("b", { altKey: true });
  expect(native.toggle.mock.calls).toEqual([
    ["a", "b"],
    ["a", "b"],
  ]);
  click("c", { altKey: true });
  expect(native.toggle).toHaveBeenLastCalledWith("a", "c");

  click("d", { shiftKey: true, altKey: true });
  expect(native.toggle).toHaveBeenCalledTimes(3);
  expect(selected()).toEqual(["a", "b", "c", "d"]);
});

test("Plain Chrome click drops the whole multi-selection; a menu click keeps its targets (sidebar)", async () => {
  const subject = await list();
  const get = (id: string) =>
    subject.screen.container.querySelector<HTMLButtonElement>(
      `[data-zephium-tab-id="${id}"] .tab-open`,
    )!;
  const keys = (element: HTMLElement, key: string, ctrlKey = false) =>
    element.dispatchEvent(
      new KeyboardEvent("keydown", { key, ctrlKey, bubbles: true, cancelable: true }),
    );
  const selected = () =>
    [...subject.screen.container.querySelectorAll<HTMLElement>('[data-multi-selected="true"]')].map(
      (item) => item.dataset.zephiumTabId,
    );
  const external = document.createElement("button");
  const keep = document.createElement("div");
  const menu = document.createElement("button");
  keep.className = "ui-menu-point";
  keep.append(menu);
  document.body.append(external, keep);
  try {
    let acted = 0;
    external.addEventListener("click", () => {
      acted += 1;
    });
    get("b").focus();
    keys(get("b"), "a", true);
    flushSync();
    expect(selected()).toEqual(["a", "b", "c", "d"]);
    menu.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    flushSync();
    expect(selected()).toEqual(["a", "b", "c", "d"]);
    external.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    flushSync();
    expect(acted).toBe(1);
    expect(selected()).toEqual([]);

    get("b").dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: true }));
    flushSync();
    expect(selected()).toEqual(["a", "b"]);
    get("b").click();
    flushSync();
    expect(selected()).toEqual([]);
  } finally {
    external.remove();
    keep.remove();
  }
});

test("sidebar reflects group color changes and pointer drops enter and leave the exact group", async () => {
  const make = (collapsed: boolean, color: string): SidebarNodeView[] => [
    { id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } },
    {
      id: "group",
      parent_id: null,
      section: "today",
      kind: {
        type: "folder",
        name: "Study",
        collapsed,
        appearance: { color, show_title: true },
      } as SidebarNodeView["kind"],
    },
    { id: "b", parent_id: "group", section: "today", kind: { type: "tab", tab_id: "b" } },
    { id: "c", parent_id: null, section: "today", kind: { type: "tab", tab_id: "c" } },
  ];
  const { screen, row, button, publishNodes } = await list({
    nodes: make(true, "blue"),
    all: open.slice(0, 3),
  });
  const mouse = async (handle: HTMLButtonElement, x: number, y: number) => {
    const from = handle.getBoundingClientRect();
    const start = { clientX: from.left + from.width / 2, clientY: from.top + from.height / 2 };
    const init = { bubbles: true, pointerId: 1, button: 0, isPrimary: true };
    handle.dispatchEvent(new PointerEvent("pointerdown", { ...init, ...start }));
    handle.dispatchEvent(
      new PointerEvent("pointermove", { ...init, ...start, clientY: start.clientY + 9 }),
    );
    handle.dispatchEvent(new PointerEvent("pointermove", { ...init, clientX: x, clientY: y }));
    await new Promise<void>((done) => requestAnimationFrame(() => done()));
    handle.dispatchEvent(new PointerEvent("pointerup", { ...init, clientX: x, clientY: y }));
    flushSync();
  };
  const group = screen.getByRole("button", { name: /Study/ }).element() as HTMLButtonElement;
  const gr = group.getBoundingClientRect();
  await mouse(button("c"), gr.left + gr.width / 2, gr.top + gr.height / 2);
  expect(native.folder).toHaveBeenCalledExactlyOnceWith({
    action: "move_in",
    id: "c",
    folder: "group",
  });
  expect(group.getAttribute("aria-expanded")).toBe("false");

  await publishNodes(make(false, "blue"));
  expect(row("b").dataset.folderColor).toBe("blue");
  const fill = () => getComputedStyle(row("b"), "::after").backgroundColor;
  const headerFill = () =>
    getComputedStyle(
      screen.getByRole("button", { name: "Study" }).element().closest("li")!,
      "::after",
    ).backgroundColor;
  const oldColor = fill();
  expect(oldColor).not.toBe("rgba(0, 0, 0, 0)");
  expect(oldColor).toBe(headerFill());
  await publishNodes(make(false, "orange"));
  expect(row("b").dataset.folderColor).toBe("orange");
  expect(fill()).not.toBe(oldColor);
  expect(fill()).toBe(headerFill());
  expect(row("a").dataset.folderColor).toBeUndefined();

  const dest = row("a").getBoundingClientRect();
  await mouse(button("b"), dest.left + dest.width / 2, dest.top + 2);
  await expect.poll(() => native.essential.mock.calls).toEqual([["b", false, "a"]]);
  expect(native.folder).toHaveBeenCalledTimes(1);
});
test("a native page-surface click clears the multi-selection without changing tab focus", async () => {
  const { screen } = await list();
  const item = screen.container.querySelector<HTMLButtonElement>(
    '[data-zephium-tab-id="b"] .tab-open',
  )!;
  item.focus();
  item.dispatchEvent(
    new KeyboardEvent("keydown", { key: "a", ctrlKey: true, bubbles: true, cancelable: true }),
  );
  flushSync();
  expect(screen.container.querySelectorAll('[data-multi-selected="true"]').length).toBeGreaterThan(
    1,
  );
  emitNativeEvent("uiCommand", "tab.selection.pageClick");
  flushSync();
  expect(screen.container.querySelectorAll('[data-multi-selected="true"]')).toHaveLength(0);
  expect(document.activeElement).toBe(item);
});

test("the sidebar opens and anchors the editor for an explicitly created group only once", async () => {
  await uiCommands.init();
  const { screen, snapshot, publishNodes } = await list();
  const folder: SidebarNodeView = {
    id: "fresh",
    section: "today",
    parent_id: null,
    kind: {
      type: "folder",
      name: "Study",
      collapsed: false,
      appearance: { color: "red", show_title: true },
    },
  };
  await publishNodes([
    folder,
    ...snapshot.nodes.map((item) => (item.id === "a" ? { ...item, parent_id: "fresh" } : item)),
  ]);
  expect(native.folderMenu).not.toHaveBeenCalled();
  emitNativeEvent("uiCommand", "tab.folder.created:fresh");
  const button = screen.getByRole("button", { name: "Study" }).element();
  const box = button.getBoundingClientRect();
  await expect
    .poll(() => native.folderMenu.mock.calls)
    .toEqual([
      [
        "fresh",
        box.left + Math.min(box.width / 2, 12),
        box.bottom,
        {
          pinned: false,
          show_title: true,
          color: "red",
          tabs: 1,
          create_editor: true,
        },
      ],
    ]);
  await publishNodes([folder, ...snapshot.nodes.map((item) => ({ ...item, parent_id: "fresh" }))]);
  expect(native.folderMenu).toHaveBeenCalledTimes(1);
});

async function settledAnimations(container: HTMLElement) {
  await new Promise((resolve) => requestAnimationFrame(resolve));
  await Promise.allSettled(
    // The scroller's edge masks use scroll timelines and never settle at rest.
    Array.from(container.querySelectorAll("[data-motion-key]"))
      .flatMap((row) => row.getAnimations())
      .filter(
        (animation) =>
          animation.timeline === document.timeline &&
          animation.playState === "running" &&
          animation.effect?.getTiming().iterations !== Infinity,
      )
      .map((animation) => animation.finished),
  );
}

const shots = import.meta.env.VITE_FOLIO_SHOTS;
if (shots) {
  test.each(["light", "dark"])(
    "captures the $theme sidebar with folded split members",
    async (theme) => {
      document.documentElement.dataset.theme = theme;
      const previousBackground = document.body.style.background;
      document.body.style.background = "var(--color-chrome)";
      try {
        const { screen, publishNodes } = await list({
          nodes: splitAcrossFolders(),
          split: ["c", "a"],
        });
        await page.screenshot({
          path: shots + "/vertical-" + theme + ".png",
          element: screen.container,
        });
        await publishNodes(
          splitAcrossFolders().map((node) =>
            node.kind.type === "folder"
              ? { ...node, kind: { ...node.kind, collapsed: false } }
              : node,
          ),
        );
        await settledAnimations(screen.container);
        await page.screenshot({
          path: shots + "/vertical-expanded-" + theme + ".png",
          element: screen.container,
        });
        screen.unmount();
        for (const split of [
          ["a", "b"],
          ["b", "c", "d"],
        ]) {
          const side = await list({ split });
          await settledAnimations(side.screen.container);
          await page.screenshot({
            path: shots + "/vertical-joined-" + split.length + "-" + theme + ".png",
            element: side.screen.container,
          });
          side.screen.unmount();
        }
      } finally {
        document.body.style.background = previousBackground;
        delete document.documentElement.dataset.theme;
      }
    },
  );
}

test.each(["clipped", "visible", "moved"] as const)(
  "keyboard separation restores vertical focus when %s",
  async (scenario) => {
    const all = [
      ...open,
      ...Array.from({ length: 25 }, (_, i) => tabFixture({ id: "extra-" + i })),
    ];
    const { screen, button, row, publish } = await list({ all, split: ["a", "b"] });
    screen.container.style.cssText = "display:flex;flex-direction:column;height:240px";
    const scroller = screen.container.querySelector<HTMLElement>(".tab-scroller")!;
    expect(scroller.scrollHeight).toBeGreaterThan(scroller.clientHeight);
    scroller.scrollTop = scenario === "visible" ? 0 : scroller.scrollHeight;
    const pagePosition = [window.scrollX, window.scrollY];
    const before = scroller.scrollTop;
    const intersects = () => {
      const a = button("a").getBoundingClientRect();
      const r = scroller.getBoundingClientRect();
      return a.bottom > r.top && a.top < r.bottom;
    };
    expect(intersects()).toBe(scenario === "visible");
    const separate = screen.getByRole("button", { name: "Actions for the pages side by side" });
    await expect.element(separate).toBeVisible();
    (separate.element() as HTMLButtonElement).focus();
    await userEvent.keyboard("{Enter}");
    expect(native.menu).toHaveBeenCalledOnce();
    const other = screen
      .getByRole("button", { name: "New tab", exact: true })
      .element() as HTMLButtonElement;
    if (scenario === "moved") other.focus();
    publish({ split_group: null });
    await expect
      .poll(() => document.activeElement)
      .toBe(scenario === "moved" ? other : button("a"));
    if (scenario !== "moved") expect(intersects()).toBe(true);
    expect([window.scrollX, window.scrollY]).toEqual(pagePosition);
    if (scenario === "visible") expect(scroller.scrollTop).toBe(before);
    expect(row("a")).not.toBeNull();
    expect(row("b")).not.toBeNull();
  },
);
