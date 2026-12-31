import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import "$styles/global.css";
import type { SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { preferences } from "$domain/preferences";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import TabStrip from "../components/TabStrip.svelte";
import { sidebarTree } from "../lib/sidebar-model";

const native = vi.hoisted(() => ({
  open: vi.fn(async () => ({ accepted: true, operation_id: null })),
  setEssential: vi.fn(async (_id: string, _essential: boolean, _before: string | null) => ({
    accepted: true,
    operation_id: null,
  })),
  setPinned: vi.fn(async () => ({ accepted: true, operation_id: null })),
  folder: vi.fn(async () => ({ accepted: true, operation_id: null })),
  folderMenu: vi.fn(async () => true),
  tabMenu: vi.fn(async () => true),
  split: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  detach: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  toggle: vi.fn(async (_active: string, _other: string) => ({
    accepted: true,
    operation_id: null,
  })),
  dragOver: vi.fn(async () => undefined),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsOpen: native.open,
    tabsSetEssential: native.setEssential,
    tabsSetPinned: native.setPinned,
    tabsFolder: native.folder,
    tabFolderMenuPopup: native.folderMenu,
    tabMenuPopup: native.tabMenu,
    tabsSplit: native.split,
    tabsToggleClickedSplit: native.toggle,
    tabsLeaveSplit: native.detach,
    tabDragOver: native.dragOver,
    tabDrop: async () => ({ accepted: true, operation_id: null }),
  });
});

vi.mock("$domain/operations", () => ({
  settle: async () => ({ outcome: "succeeded" }),
}));

afterEach(() => {
  tabs.dispose();
  preferences.dispose();
  uiCommands.dispose();
  native.open.mockClear();
  native.setEssential.mockClear();
  native.setPinned.mockClear();
  native.folder.mockClear();
  native.folderMenu.mockClear();
  native.tabMenu.mockClear();
  native.split.mockClear();
  native.detach.mockClear();
  native.toggle.mockClear();
  native.dragOver.mockClear();
});

let projectionSequence = Date.now();
const space = spaceFixture("space-1", "Today");
const pinnedTab = tabFixture({ id: "p1", title: "Pinned" });
const favoriteTab = tabFixture({ id: "e1", title: "Kept" });
const baseTabs = [
  pinnedTab,
  favoriteTab,
  tabFixture({ id: "a", title: "Tab a" }),
  tabFixture({ id: "b", title: "Tab b" }),
  tabFixture({ id: "c", title: "Tab c" }),
];

async function strip(
  onSelect: (id: string) => void = () => {},
  extra = 0,
  width = 900,
  more: TabView[] = [],
  withCollapsedFolder = false,
  split: string[] | null = null,
  appearance?: { color: string | null; show_title: boolean },
  collapse = true,
  folderName = "Study",
  active = "a",
) {
  const open = [
    ...baseTabs,
    ...more,
    ...Array.from({ length: extra }, (_, index) =>
      tabFixture({ id: `x${index}`, title: `Extra ${index}` }),
    ),
  ];
  await page.viewport(width, 300);
  await tabs.init();
  const section = (id: string) => (id === "p1" ? "pinned" : id === "e1" ? "favorites" : "today");
  const nodes: SidebarNodeView[] = open.map((tab) => ({
    id: tab.id,
    parent_id: withCollapsedFolder && (tab.id === "b" || tab.id === "c") ? "study" : null,
    section: section(tab.id),
    kind: { type: "tab", tab_id: tab.id },
  }));
  if (withCollapsedFolder) {
    nodes.splice(
      nodes.findIndex((node) => node.parent_id === "study"),
      0,
      {
        id: "study",
        parent_id: null,
        section: "today",
        kind: {
          type: "folder",
          name: folderName,
          collapsed: collapse,
          ...(appearance ? { appearance } : {}),
        },
      },
    );
  }
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++projectionSequence),
    profile: null,
    spaces: [space],
    active_space_id: space.id,
    nodes,
    tabs: open,
    active,
    split_group: split ? { members: split } : null,
  });
  flushSync();
  const tree = sidebarTree(nodes, open);
  return render(TabStrip, {
    pinned: tree.pinned,
    favorites: tree.favorites,
    today: tree.today,
    splitting: false,
    onSelect,
  });
}

const chip = (container: HTMLElement, id: string) =>
  container.querySelector<HTMLElement>(`[data-zephium-tab-id="${id}"]`)!;
const openButton = (container: HTMLElement, id: string) =>
  chip(container, id).querySelector<HTMLElement>(".tab-open")!;

const frame = () => new Promise((resolve) => requestAnimationFrame(() => resolve(undefined)));

function dragAcross(handle: HTMLElement, to: { x: number; y: number }) {
  const from = handle.getBoundingClientRect();
  const start = { x: from.left + from.width / 2, y: from.top + from.height / 2 };
  const init = { bubbles: true, pointerId: 1, button: 0, isPrimary: true };
  handle.dispatchEvent(new PointerEvent("pointerdown", { ...init, ...start }));
  handle.dispatchEvent(
    new PointerEvent("pointermove", { ...init, clientX: start.x + 9, clientY: start.y }),
  );
  handle.dispatchEvent(new PointerEvent("pointermove", { ...init, clientX: to.x, clientY: to.y }));
  return init;
}

test("every tab stands exactly once, pinned without a close control", async () => {
  const screen = await strip();
  for (const tab of baseTabs) {
    expect(screen.container.querySelectorAll(`[data-zephium-tab-id="${tab.id}"]`)).toHaveLength(1);
    expect(
      chip(screen.container, tab.id).querySelector("[data-zephium-tab-label]")?.textContent,
    ).toBe(tab.title);
  }
  expect(chip(screen.container, "p1").querySelector(".tab-close")).toBeNull();
  expect(chip(screen.container, "a").querySelector(".tab-close")).not.toBeNull();
  expect(chip(screen.container, "p1").classList.contains("top-tab-pinned")).toBe(true);
});

test("the top strip shows a collapsed folder instead of its hidden tabs", async () => {
  const screen = await strip(() => {}, 0, 900, [], true);
  const folder = screen.getByRole("button", { name: /Study.*2/ });
  await expect.element(folder).toHaveAttribute("aria-expanded", "false");
  expect(screen.container.querySelector('[data-zephium-tab-id="b"]')).toBeNull();
  expect(screen.container.querySelector('[data-zephium-tab-id="c"]')).toBeNull();

  await folder.click();
  expect(native.folder).toHaveBeenCalledWith({
    action: "set_collapsed",
    folder: "study",
    collapsed: false,
  });
  // An admitted request alone must not replace the authoritative projection.
  await expect.element(folder).toHaveAttribute("aria-expanded", "false");
});

test("Ctrl and Shift select chips without activation and arm the group menu", async () => {
  const picked: string[] = [];
  const screen = await strip((id) => picked.push(id));
  openButton(screen.container, "b").dispatchEvent(
    new MouseEvent("click", { bubbles: true, ctrlKey: true }),
  );
  flushSync();
  expect(picked).toEqual([]);
  expect(chip(screen.container, "a").getAttribute("data-multi-selected")).toBe("true");
  expect(chip(screen.container, "b").getAttribute("data-multi-selected")).toBe("true");

  openButton(screen.container, "c").dispatchEvent(
    new MouseEvent("click", { bubbles: true, shiftKey: true }),
  );
  flushSync();
  expect(chip(screen.container, "c").getAttribute("data-multi-selected")).toBe("true");
  openButton(screen.container, "c").dispatchEvent(
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: 44,
      clientY: 28,
    }),
  );
  expect(native.tabMenu).toHaveBeenLastCalledWith(
    "c",
    44,
    28,
    expect.objectContaining({ selection: ["b", "c"] }),
  );
  expect(picked).toEqual([]);
});

test("a pinned/open split keeps both chips in native order with one menu between them", async () => {
  const screen = await strip(() => {}, 0, 900, [], false, ["b", "p1"]);
  const order = () =>
    [...screen.container.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")].map(
      (row) => row.dataset.zephiumTabId,
    );
  expect(order()).toEqual(["p1", "e1", "a", "b", "c"]);
  expect(chip(screen.container, "p1").closest("[data-pinned-drop]")).not.toBeNull();
  expect(chip(screen.container, "b").closest("[data-tabs-drop]")).not.toBeNull();
  for (const id of ["p1", "b"]) {
    expect(chip(screen.container, id).dataset.splitMark).toBe("detached");
    expect(openButton(screen.container, id).getAttribute("aria-label")).toContain("Split group");
  }
  // A pinned tab is its mark alone: it wears a sign, and the menu is the other's.
  expect(chip(screen.container, "p1").querySelector(".split-badge")).not.toBeNull();
  const marks = screen.container.querySelectorAll<HTMLButtonElement>("[data-split-seam]");
  expect(marks).toHaveLength(1);
  marks[0]!.click();
  expect(native.tabMenu).toHaveBeenCalledExactlyOnceWith(
    "b",
    expect.any(Number),
    expect.any(Number),
    expect.objectContaining({ split_only: true, selection: ["b", "p1"] }),
  );
  expect(order()).toEqual(["p1", "e1", "a", "b", "c"]);
});

test("adjacent split partners in one folder keep their tab rows and share a cover", async () => {
  const screen = await strip(
    undefined,
    0,
    1024,
    [],
    true,
    ["c", "b"],
    {
      color: "blue",
      show_title: true,
    },
    false,
  );
  const tabsInStrip = [...screen.container.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")];
  expect(tabsInStrip.map((row) => row.dataset.zephiumTabId)).toEqual(["p1", "e1", "a", "b", "c"]);
  for (const [id, mark] of [
    ["b", "start"],
    ["c", "end"],
  ] as const) {
    const row = chip(screen.container, id);
    expect(row.dataset.folderColor).toBe("blue");
    expect(row.dataset.splitMark).toBe(mark);
    expect(row.dataset.cover).toBe(id === "b" ? "middle" : "end");
    expect(row.dataset.pane).toBe(id === "b" ? "1" : "0");
    expect(getComputedStyle(row, "::after").backgroundColor).not.toBe("rgba(0, 0, 0, 0)");
    expect(row.querySelectorAll("[data-zephium-tab-label]")).toHaveLength(1);
  }
  expect(chip(screen.container, "b").nextElementSibling).toBe(chip(screen.container, "c"));
});

test("a folded folder keeps a split partner visible and hides the unrelated child", async () => {
  const screen = await strip(undefined, 0, 1024, [], true, ["a", "b"]);
  await expect
    .element(screen.getByRole("button", { name: /Study.*2/ }))
    .toHaveAttribute("aria-expanded", "false");
  await expect.element(screen.getByRole("button", { name: "Tab b — Split group" })).toBeVisible();
  expect(screen.container.querySelector('[data-zephium-tab-id="c"]')).toBeNull();
  expect(chip(screen.container, "b").dataset.splitMark).toBe("detached");
});

test("right clicking a folder opens its own menu", async () => {
  const screen = await strip(() => {}, 0, 900, [], true);
  const folder = screen.getByRole("button", { name: /Study.*2/ });
  await expect.element(folder).toBeVisible();

  folder.element().dispatchEvent(
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: 34,
      clientY: 28,
    }),
  );
  expect(native.folderMenu).toHaveBeenCalledWith("study", 34, 28, {
    color: null,
    tabs: 2,
    pinned: false,
    show_title: false,
  });
});

test("F2 edits a folder in place and Enter submits its new name", async () => {
  const screen = await strip(() => {}, 0, 900, [], true);
  const folder = screen.getByRole("button", { name: /Study.*2/ });
  await expect.element(folder).toBeVisible();

  folder.element().dispatchEvent(new KeyboardEvent("keydown", { key: "F2", bubbles: true }));
  const name = screen.getByRole("textbox", { name: "Rename Folder" });
  await name.fill("Archive");
  name.element().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
  await expect
    .poll(() => native.folder.mock.calls)
    .toEqual([[{ action: "rename", folder: "study", name: "Archive" }]]);
});

test("choosing a chip asks for its tab, and the plus opens a new one", async () => {
  const picked: string[] = [];
  const screen = await strip((id) => picked.push(id));
  openButton(screen.container, "b").click();
  expect(picked).toEqual(["b"]);
  screen.container.querySelector<HTMLButtonElement>(".strip-new")!.click();
  expect(native.open).toHaveBeenCalledTimes(1);
});

test("a tab with nothing open is named in the interface language and wears the browser's letter", async () => {
  const blank = tabFixture({ id: "n", title: "New Tab", url: null });
  const screen = await strip(() => {}, 0, 900, [blank]);
  const entry = chip(screen.container, "n");
  // Native keeps verifying the projected title through the sentinel; only
  // what is drawn follows the language.
  expect(entry.querySelector("[data-zephium-tab-label]")?.textContent).toBe("New Tab");
  expect(entry.querySelector(".tab-label")?.textContent).toBe("New tab");
  expect(entry.querySelector("[data-favicon] svg path")?.getAttribute("transform")).toContain(
    "scale(0.1935)",
  );
  // A tab with a page keeps its own title and the globe.
  expect(chip(screen.container, "a").querySelector(".tab-label")?.textContent).toBe("Tab a");
});

test("the new-tab button stands right after the last tab and stays in view when the row scrolls", async () => {
  const screen = await strip();
  const plus = () => screen.container.querySelector<HTMLElement>(".strip-new")!;
  const last = chip(screen.container, "c").getBoundingClientRect();
  // Few tabs: the button follows the last one, the empty rest is still the
  // window's drag handle and a drop target.
  expect(plus().getBoundingClientRect().left - last.right).toBeLessThanOrEqual(8);
  expect(plus().getBoundingClientRect().left).toBeGreaterThanOrEqual(last.right);
  const space = screen.container.querySelector<HTMLElement>(".strip-space")!;
  expect(space.getBoundingClientRect().left).toBeGreaterThanOrEqual(
    plus().getBoundingClientRect().right,
  );
  expect(space.hasAttribute("data-tauri-drag-region")).toBe(true);
  expect(space.hasAttribute("data-tabs-drop")).toBe(true);
  // The tabs keep their basis.
  expect(Math.round(last.width)).toBe(173);
});

test("with more tabs than fit, the row scrolls and the new-tab button stays inside the window", async () => {
  const screen = await strip(() => {}, 14, 900);
  const plus = screen.container.querySelector<HTMLElement>(".strip-new")!;
  const scroller = screen.container.querySelector<HTMLElement>(".strip-scroller")!;
  await frame();
  expect(scroller.scrollWidth).toBeGreaterThan(scroller.clientWidth);
  const box = plus.getBoundingClientRect();
  expect(box.right).toBeLessThanOrEqual(window.innerWidth);
  expect(box.left).toBeGreaterThanOrEqual(scroller.getBoundingClientRect().right);
  expect(
    plus.contains(document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2)),
  ).toBe(true);
});

test("dragging a tab across the strip reorders it among the open tabs", async () => {
  const screen = await strip();
  const handle = openButton(screen.container, "a");
  const target = chip(screen.container, "c").getBoundingClientRect();
  const init = dragAcross(handle, { x: target.right - 2, y: target.top + target.height / 2 });
  await frame();
  handle.dispatchEvent(
    new PointerEvent("pointerup", {
      ...init,
      clientX: target.right - 2,
      clientY: target.top + target.height / 2,
    }),
  );
  await expect.poll(() => native.setEssential.mock.calls.length).toBe(1);
  // Dropped at the last tab's far edge: before it or past it, by the tie at
  // its centre — either way after b, never back at the head.
  const [id, essential, before] = native.setEssential.mock.calls[0]!;
  expect(id).toBe("a");
  expect(essential).toBe(false);
  expect(["c", null]).toContain(before);
  expect(native.setPinned).not.toHaveBeenCalled();
});

test("dropping a tab onto the centre of another proposes the exact pair before grouping", async () => {
  const screen = await strip();
  const handle = openButton(screen.container, "a");
  const target = chip(screen.container, "c").getBoundingClientRect();
  const point = { x: target.left + target.width / 2, y: target.top + target.height / 2 };
  const init = dragAcross(handle, point);
  await frame();
  handle.dispatchEvent(
    new PointerEvent("pointerup", { ...init, clientX: point.x, clientY: point.y }),
  );
  expect(native.folder).not.toHaveBeenCalled();
  expect(tabs.folderDraft()?.ids).toEqual(["c", "a"]);
  tabs.cancelFolderDraft(tabs.folderDraft()!.request);
  expect(tabs.folderDraft()).toBeNull();
  expect(native.setEssential).not.toHaveBeenCalled();
});

test("dropping a tab on the pinned marks pins it at their end", async () => {
  const screen = await strip();
  const handle = openButton(screen.container, "a");
  const target = chip(screen.container, "p1").getBoundingClientRect();
  const init = dragAcross(handle, { x: target.right - 2, y: target.top + target.height / 2 });
  await frame();
  handle.dispatchEvent(
    new PointerEvent("pointerup", {
      ...init,
      clientX: target.right - 2,
      clientY: target.top + target.height / 2,
    }),
  );
  await expect.poll(() => native.setPinned.mock.calls.length).toBe(1);
  expect(native.setPinned).toHaveBeenCalledWith("a", true, null);
  expect(native.setEssential).not.toHaveBeenCalled();
});

test("the one mark on a pair's seam scrolls with it and opens its menu from the keyboard", async () => {
  const screen = await strip(() => {}, 15, 670, [], false, ["a", "b"]);
  const marks = screen.container.querySelectorAll<HTMLButtonElement>("[data-split-seam]");
  expect(marks).toHaveLength(1);
  const mark = marks[0]!;
  const [a, b] = ["a", "b"].map((id) => chip(screen.container, id));
  expect(a!.contains(mark)).toBe(true);
  const plate = openButton(screen.container, "a").getBoundingClientRect();
  const seam = mark.getBoundingClientRect();
  const next = openButton(screen.container, "b").getBoundingClientRect();
  expect(seam.left).toBeGreaterThanOrEqual(plate.right);
  expect(seam.right).toBeLessThanOrEqual(next.left);
  expect(Math.abs(plate.width - next.width)).toBeLessThan(6);
  expect(a!.getBoundingClientRect().width).toBeGreaterThanOrEqual(77);
  expect(b!.getBoundingClientRect().width).toBeGreaterThanOrEqual(77);
  mark.focus();
  await userEvent.keyboard("{Enter}");
  expect(native.tabMenu).toHaveBeenCalledExactlyOnceWith(
    "a",
    seam.left,
    seam.bottom + 4,
    expect.objectContaining({ split_only: true, selection: ["a", "b"] }),
  );
  expect(screen.container.querySelectorAll("[data-split-mark]")).toHaveLength(2);
});

test("dragging a split tab to the strip leaves its split before moving", async () => {
  const screen = await strip(undefined, 0, 900, [], false, ["a", "b"]);
  const handle = openButton(screen.container, "b");
  const target = chip(screen.container, "c").getBoundingClientRect();
  const point = { x: target.right - 2, y: target.top + target.height / 2 };
  const init = dragAcross(handle, point);
  await frame();
  handle.dispatchEvent(
    new PointerEvent("pointerup", { ...init, clientX: point.x, clientY: point.y }),
  );
  expect(native.detach).toHaveBeenCalledExactlyOnceWith("b");
});

test("Alt-only clicks request a split from the current tab without activating the other tab", async () => {
  const selected: string[] = [];
  const screen = await strip((id) => selected.push(id));
  openButton(screen.container, "b").dispatchEvent(
    new MouseEvent("click", { bubbles: true, altKey: true }),
  );
  expect(native.toggle).toHaveBeenCalledExactlyOnceWith("a", "b");
  expect(selected).toEqual([]);

  openButton(screen.container, "a").dispatchEvent(
    new MouseEvent("click", { bubbles: true, altKey: true }),
  );
  expect(native.toggle).toHaveBeenCalledTimes(1);

  openButton(screen.container, "c").dispatchEvent(
    new MouseEvent("click", { bubbles: true, altKey: true, ctrlKey: true }),
  );
  expect(native.toggle).toHaveBeenCalledTimes(1);
  expect(selected).toEqual([]);

  openButton(screen.container, "b").dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(selected).toEqual(["b"]);
});

test("Plain Chrome click drops the whole multi-selection; a menu click keeps its targets (top)", async () => {
  const subject = await strip().then((screen) => ({ screen }));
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
    expect(selected()).toEqual(["p1", "a", "b", "c"]);
    menu.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 }));
    flushSync();
    expect(selected()).toEqual(["p1", "a", "b", "c"]);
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

test("collapsed top group shows its count without the visible title and opens its menu by keyboard", async () => {
  const screen = await strip(undefined, 0, 900, [], true, null, {
    color: "blue",
    show_title: false,
  });
  const group = screen.getByRole("button", { name: /Study/ }).element() as HTMLButtonElement;
  expect(group.innerText.trim()).toBe("2");
  expect(group.dataset.folderColor).toBe("blue");
  expect(group.title).toMatch(/Study/);
  group.focus();
  group.dispatchEvent(
    new KeyboardEvent("keydown", { key: "F10", shiftKey: true, bubbles: true, cancelable: true }),
  );
  expect(native.folderMenu).toHaveBeenCalledOnce();
});

test("left dragging enters a closed top-strip group without opening it", async () => {
  const screen = await strip(undefined, 0, 900, [], true, null, {
    color: "red",
    show_title: false,
  });
  const group = screen.getByRole("button", { name: /Study/ }).element() as HTMLButtonElement;
  const r = group.getBoundingClientRect();
  const point = { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  const handle = openButton(screen.container, "a");
  const init = dragAcross(handle, point);
  await frame();
  expect(group.hasAttribute("data-tab-drop-target")).toBe(true);
  expect(getComputedStyle(group).outlineStyle).toBe("dashed");
  if (import.meta.env.VITE_FOLIO_SHOTS) {
    await page.screenshot({
      path: import.meta.env.VITE_FOLIO_SHOTS + "/horizontal-folder-drop.png",
    });
  }
  handle.dispatchEvent(
    new PointerEvent("pointerup", { ...init, clientX: point.x, clientY: point.y }),
  );
  expect(group.hasAttribute("data-tab-drop-target")).toBe(false);
  expect(native.folder).toHaveBeenCalledExactlyOnceWith({
    action: "move_in",
    id: "a",
    folder: "study",
  });
  expect(group.getAttribute("aria-expanded")).toBe("false");
});

test("a group color reaches top-strip child tabs and edge dropping a child puts it before an ordinary tab", async () => {
  const screen = await strip(
    undefined,
    0,
    900,
    [],
    true,
    null,
    { color: "red", show_title: true },
    false,
  );
  const a = chip(screen.container, "a");
  const b = chip(screen.container, "b");
  expect(a.dataset.folderColor).toBeUndefined();
  expect(b.dataset.folderColor).toBe("red");
  expect(getComputedStyle(a).backgroundColor).not.toBe(getComputedStyle(b).backgroundColor);
  const r = a.getBoundingClientRect();
  const point = { x: r.left + 2, y: r.top + r.height / 2 };
  const handle = openButton(screen.container, "b");
  const init = dragAcross(handle, point);
  await frame();
  handle.dispatchEvent(
    new PointerEvent("pointerup", { ...init, clientX: point.x, clientY: point.y }),
  );
  await expect.poll(() => native.setEssential.mock.calls).toEqual([["b", false, "a"]]);
  expect(native.folder).not.toHaveBeenCalled();
});
test("a native page-surface click clears the multi-selection without changing tab focus", async () => {
  const screen = await strip();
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

test("an always-name group stays compact with its chosen name in the collapsed strip", async () => {
  const subject = await strip(undefined, 0, 900, [], true, null, {
    color: "blue",
    show_title: true,
  });
  const button = subject.getByRole("button", { name: /Study/ }).element() as HTMLButtonElement;
  expect(button.getAttribute("aria-expanded")).toBe("false");
  expect(button.querySelector(".group-title")?.textContent).toBe("Study");
  expect(button.querySelector(".group-count")?.textContent).toBe("2");
});

test("narrow split overflow keeps a pinned mark and a single-line folder title", async () => {
  const name = "Research, references and long project names";
  const { container, getByRole } = await strip(
    undefined,
    7,
    670,
    [],
    true,
    ["b", "p1"],
    {
      color: "blue",
      show_title: true,
    },
    true,
    name,
    "b",
  );
  const pinned = chip(container, "p1");
  const slot = pinned.closest("ul")!.getBoundingClientRect();
  const tile = pinned.getBoundingClientRect();
  expect(slot.width).toBeGreaterThanOrEqual(tile.width);
  expect(tile.left).toBeGreaterThanOrEqual(slot.left);
  expect(tile.right).toBeLessThanOrEqual(slot.right);
  const group = getByRole("button", { name: name + " · 2" }).element();
  const title = group.querySelector<HTMLElement>(".group-title")!;
  expect(group.getAttribute("title")).toBe(name + " · 2");
  expect(getComputedStyle(title).whiteSpace).toBe("nowrap");
  expect(title.scrollWidth).toBeGreaterThan(title.clientWidth);
  expect(title.getBoundingClientRect().height).toBeLessThan(group.getBoundingClientRect().height);
  expect(openButton(container, "b").getAttribute("aria-current")).toBe("page");
});

test("a collapsed folder occupies just its visible width before the next top tab", async () => {
  const subject = await strip(undefined, 1, 675, [], true);
  const group = subject.getByRole("button", { name: /Study/ }).element() as HTMLButtonElement;
  const folder = group.getBoundingClientRect();
  const slot = group.closest("li")!.getBoundingClientRect();
  const next = chip(subject.container, "x0").getBoundingClientRect();
  expect(folder.width).toBeLessThan(62);
  expect(slot.width - folder.width).toBeLessThan(2);
  expect(Math.abs(next.left - folder.right - 3)).toBeLessThan(2);
});

test("Alt-clicking the partner asks native to separate the current top-strip pair", async () => {
  const screen = await strip(undefined, 0, 900, [], false, ["a", "b"]);
  const partner = openButton(screen.container, "b");
  expect(partner.title).toContain("separate");
  partner.dispatchEvent(new MouseEvent("click", { bubbles: true, altKey: true }));
  expect(native.toggle).toHaveBeenCalledExactlyOnceWith("a", "b");
  const rightAlt = new MouseEvent("click", { bubbles: true, altKey: true });
  Object.defineProperty(rightAlt, "getModifierState", {
    value: (key: string) => key === "AltGraph",
  });
  partner.dispatchEvent(rightAlt);
  expect(native.toggle).toHaveBeenCalledTimes(1);
  window.dispatchEvent(
    new KeyboardEvent("keydown", { key: "Alt", code: "AltLeft", bubbles: true }),
  );
  expect(native.toggle).toHaveBeenCalledTimes(1);
});

test("the top strip anchors an editor only to the newly created folder, including when projected before its first mount", async () => {
  await uiCommands.init();
  emitNativeEvent("uiCommand", "tab.folder.created:study");
  const subject = await strip(undefined, 0, 900, [], true, null, undefined, false);
  const group = subject.getByRole("button", { name: "Study" }).element();
  const box = group.getBoundingClientRect();
  await expect
    .poll(() => native.folderMenu.mock.calls)
    .toEqual([
      [
        "study",
        box.left + Math.min(box.width / 2, 12),
        box.bottom,
        {
          pinned: false,
          show_title: false,
          color: null,
          tabs: 2,
          create_editor: true,
        },
      ],
    ]);
  emitNativeEvent("uiCommand", "tab.folder.created:not-this-group");
  flushSync();
  expect(native.folderMenu).toHaveBeenCalledTimes(1);
});

test("restoring a regular group does not open its editor", async () => {
  await uiCommands.init();
  await strip(undefined, 0, 900, [], true);
  expect(native.folderMenu).not.toHaveBeenCalled();
});

test("the cover and its rows respect reduced motion without hiding the pane marks", async () => {
  const root = document.documentElement;
  const previous = root.dataset.reduceMotion;
  root.dataset.reduceMotion = "true";
  try {
    const { container } = await strip(
      undefined,
      0,
      670,
      [],
      true,
      ["b", "c"],
      { color: "blue", show_title: true },
      false,
    );
    const row = chip(container, "b");
    expect(parseFloat(getComputedStyle(row).transitionDuration)).toBeLessThan(0.001);
    expect(getComputedStyle(openButton(container, "b"), "::after").content).not.toBe("none");
    expect(container.querySelector(".group-count")?.textContent).toBe("2");
    expect(container.querySelectorAll("[data-cover]")).toHaveLength(3);
  } finally {
    if (previous === undefined) delete root.dataset.reduceMotion;
    else root.dataset.reduceMotion = previous;
  }
});

const shots = import.meta.env.VITE_FOLIO_SHOTS;
if (shots) {
  test.each([
    { width: 670, theme: "dark", split: ["b", "p1"], folded: true, extra: 7 },
    { width: 1024, theme: "light", split: ["c", "b"], folded: false, extra: 1 },
    { width: 1366, theme: "dark", split: ["c", "b"], folded: false, extra: 1 },
    { width: 670, theme: "light", split: ["b", "p1"], folded: true, extra: 7 },
    { width: 1024, theme: "dark", split: ["c", "b"], folded: false, extra: 1 },
    { width: 1366, theme: "light", split: ["c", "b"], folded: false, extra: 1 },
    { width: 1367, theme: "dark", split: ["b", "c", "x0"], folded: false, extra: 1 },
    { width: 1368, theme: "dark", split: ["a", "b", "c"], folded: undefined, extra: 1 },
    { width: 1368, theme: "light", split: ["a", "b", "c"], folded: undefined, extra: 1 },
    { width: 671, theme: "dark", split: ["a", "b"], folded: undefined, extra: 3 },
  ])("captures the $width px $theme tab strip", async ({ width, theme, split, folded, extra }) => {
    document.documentElement.dataset.theme = theme;
    const previousBackground = document.body.style.background;
    document.body.style.background = "var(--color-chrome)";
    try {
      const { container } = await strip(
        undefined,
        extra,
        width,
        [],
        folded !== undefined,
        split,
        { color: "blue", show_title: true },
        folded,
        "Research, references and long project names",
        "b",
      );
      await page.screenshot({
        element: container.querySelector<HTMLElement>(".tab-strip")!,
        path: shots + "/horizontal-" + width + "-" + theme + ".png",
      });
    } finally {
      document.body.style.background = previousBackground;
      delete document.documentElement.dataset.theme;
    }
  });
}

test.each(["clipped", "visible", "moved"] as const)(
  "keyboard separation restores horizontal focus when %s",
  async (scenario) => {
    const screen = await strip(undefined, 20, 670, [], false, ["a", "b"]);
    const scroller = screen.container.querySelector<HTMLElement>(".strip-scroller")!;
    const active = openButton(screen.container, "a");
    expect(scroller.scrollWidth).toBeGreaterThan(scroller.clientWidth);
    scroller.scrollLeft = scenario === "visible" ? 0 : scroller.scrollWidth;
    const pagePosition = [window.scrollX, window.scrollY];
    const before = scroller.scrollLeft;
    const intersects = () => {
      const a = active.getBoundingClientRect();
      const r = scroller.getBoundingClientRect();
      return a.right > r.left && a.left < r.right;
    };
    expect(intersects()).toBe(scenario === "visible");
    const separate = screen.getByRole("button", { name: "Actions for the pages side by side" });
    await expect.element(separate).toBeVisible();
    (separate.element() as HTMLButtonElement).focus();
    await userEvent.keyboard("{Enter}");
    expect(native.tabMenu).toHaveBeenCalledOnce();
    const other = screen
      .getByRole("button", { name: "New tab", exact: true })
      .element() as HTMLButtonElement;
    if (scenario === "moved") other.focus();
    flushSync(() =>
      emitNativeEvent("itemsChanged", {
        projection_revision: revision(++projectionSequence),
        profile: null,
        spaces: [space],
        active_space_id: space.id,
        nodes: tabs.sidebarNodes(),
        tabs: tabs.tabs(),
        active: "a",
        split_group: null,
      }),
    );
    await expect.poll(() => document.activeElement).toBe(scenario === "moved" ? other : active);
    if (scenario !== "moved") expect(intersects()).toBe(true);
    expect([window.scrollX, window.scrollY]).toEqual(pagePosition);
    if (scenario === "visible") expect(scroller.scrollLeft).toBe(before);
    expect(chip(screen.container, "a")).not.toBeNull();
    expect(chip(screen.container, "b")).not.toBeNull();
  },
);

test("a folder's name has the room it needs while there is any, and gives it up with the tabs", async () => {
  const name = "Studio, design and materials";
  const title = (container: HTMLElement) => {
    const element = container.querySelector<HTMLElement>(".strip-tabs .group-title")!;
    return element.scrollWidth - element.clientWidth;
  };
  const folder = { color: "blue", show_title: true };
  const wide = await strip(undefined, 1, 1366, [], true, null, folder, false, name);
  await expect.poll(() => title(wide.container)).toBeLessThanOrEqual(0);
  const last = chip(wide.container, "x0").getBoundingClientRect();
  const add = wide.container.querySelector(".strip-new")!.getBoundingClientRect();
  expect(Math.abs(last.width - 173)).toBeLessThan(2);
  expect(add.left - last.right).toBeLessThan(8);
  wide.unmount();
  const narrow = await strip(undefined, 8, 670, [], true, null, folder, false, name);
  await expect.poll(() => title(narrow.container)).toBeGreaterThan(0);
});

const labelled = (container: HTMLElement, id: string) =>
  (chip(container, id).querySelector<HTMLElement>(".tab-label")?.offsetWidth ?? 0) > 0;
const markOf = (container: HTMLElement, id: string) =>
  chip(container, id).querySelector<HTMLElement>("[data-favicon]")!;
const closeOf = (container: HTMLElement, id: string) =>
  chip(container, id).querySelector<HTMLElement>(".tab-close")!;
const inside = (inner: DOMRect, outer: DOMRect) =>
  inner.left >= outer.left - 1 && inner.right <= outer.right + 1;

for (const width of [820, 1170, 1440, 1920])
  for (const count of [5, 10, 17])
    test(`${count} tabs at ${width}px: the current one keeps its name, the others a name or a clean mark`, async () => {
      const { container } = await strip(
        undefined,
        count - 3,
        width,
        [],
        true,
        null,
        {
          color: "blue",
          show_title: true,
        },
        false,
        "Работа",
        "x0",
      );
      await frame();
      const ids = ["b", "c", ...Array.from({ length: count - 3 }, (_, index) => `x${index}`)];
      const current = chip(container, "x0").getBoundingClientRect();
      expect(current.width).toBeGreaterThanOrEqual(126);
      expect(current.width).toBeLessThanOrEqual(190.5);
      expect(labelled(container, "x0")).toBe(true);
      expect(getComputedStyle(closeOf(container, "x0")).opacity).toBe("1");
      const scroller = container.querySelector<HTMLElement>(".strip-scroller")!;
      expect(inside(current, scroller.getBoundingClientRect())).toBe(true);
      for (const id of ids.filter((id) => id !== "x0")) {
        const box = chip(container, id).getBoundingClientRect();
        expect(box.width).toBeGreaterThanOrEqual(30);
        expect(labelled(container, id)).toBe(box.width >= 84);
        if (box.width >= 84) continue;
        const mark = markOf(container, id).getBoundingClientRect();
        expect(Math.abs(mark.left + mark.width / 2 - (box.left + box.width / 2))).toBeLessThan(1);
        expect(openButton(container, id).title).toContain(openButton(container, id).ariaLabel);
      }
      // The folder says its whole name, how many tabs it holds and which way it opens.
      const title = container.querySelector<HTMLElement>(".strip-tabs .group-title")!;
      const folder = title.closest("button")!;
      expect(title.scrollWidth).toBeLessThanOrEqual(title.clientWidth);
      for (const part of [".group-count", ".folder-chevron"])
        expect(
          inside(
            folder.querySelector(part)!.getBoundingClientRect(),
            folder.closest("li")!.getBoundingClientRect(),
          ),
        ).toBe(true);
    });

test("a mark alone gives its place to the close control under the pointer and on focus", async () => {
  const { container } = await strip(undefined, 14, 820);
  const name = "Extra 6";
  const target = chip(container, "x6");
  expect(target.offsetWidth).toBeLessThan(84);
  expect(openButton(container, "x6").ariaLabel).toBe(name);
  expect(openButton(container, "x6").title).toContain(name);
  const mark = () => getComputedStyle(markOf(container, "x6")).opacity;
  const close = () => getComputedStyle(closeOf(container, "x6"));
  expect([mark(), close().opacity]).toEqual(["1", "0"]);
  // Straight away the press still belongs to the tab.
  await userEvent.hover(target);
  expect(close().pointerEvents).toBe("none");
  await expect.poll(() => [mark(), close().opacity]).toEqual(["0", "1"]);
  expect(close().pointerEvents).not.toBe("none");
  const box = target.getBoundingClientRect();
  const cross = closeOf(container, "x6").getBoundingClientRect();
  expect(Math.abs(cross.left + cross.width / 2 - (box.left + box.width / 2))).toBeLessThan(1);
  await userEvent.unhover(target);
  openButton(container, "x6").focus();
  await expect.poll(() => [mark(), close().opacity]).toEqual(["0", "1"]);
  await userEvent.keyboard("{Tab}");
  expect(document.activeElement).toBe(closeOf(container, "x6"));
});

test("a sounding tab and a close control that always shows stand beside the mark", async () => {
  const loud = tabFixture({
    id: "loud",
    title: "Radio",
    audio: { muted: false, can_mute: true, volume: 100, volume_refused: false },
  });
  const { container } = await strip(undefined, 14, 820, [loud]);
  const beside = (id: string) => {
    const mark = markOf(container, id).getBoundingClientRect();
    const cross = closeOf(container, id).getBoundingClientRect();
    expect(cross.left).toBeGreaterThanOrEqual(mark.right);
    expect(inside(cross, chip(container, id).getBoundingClientRect())).toBe(true);
  };
  beside("loud");
  await userEvent.hover(chip(container, "loud"));
  expect(getComputedStyle(markOf(container, "loud")).opacity).toBe("1");
  const speaker = chip(container, "loud").querySelector<HTMLElement>(".audio-mark")!;
  expect(speaker.offsetWidth).toBeGreaterThan(0);
  await preferences.init();
  emitNativeEvent("uiCommand", "preference.tabs.close-button=always");
  flushSync();
  await expect.poll(() => chip(container, "x3").dataset.marks).toBe("close");
  beside("x3");
  await expect.poll(() => getComputedStyle(closeOf(container, "x3")).opacity).toBe("1");
});

test("the current tab stays in view when the window narrows", async () => {
  const { container } = await strip(
    undefined,
    17,
    1920,
    [],
    false,
    null,
    undefined,
    true,
    "",
    "x16",
  );
  await page.viewport(670, 300);
  const scroller = container.querySelector<HTMLElement>(".strip-scroller")!;
  expect(scroller.scrollWidth).toBeGreaterThan(scroller.clientWidth);
  await expect
    .poll(() =>
      inside(chip(container, "x16").getBoundingClientRect(), scroller.getBoundingClientRect()),
    )
    .toBe(true);
});

test("among tight tabs the one with its video in the window keeps its mark beside the site's", async () => {
  const film = tabFixture({
    id: "film",
    title: "Film",
    video: "window",
    audio: { muted: false, can_mute: true, volume: 100, volume_refused: false },
  });
  const { container } = await strip(undefined, 14, 900, [film]);
  const tab = container.querySelector<HTMLElement>('[data-zephium-tab-id="film"]')!;
  await expect.poll(() => tab.querySelector(".video-mark")).not.toBeNull();
  const box = tab.getBoundingClientRect();
  expect(box.width).toBeLessThan(84);
  const mark = tab.querySelector(".video-mark")!.getBoundingClientRect();
  const site = tab.querySelector("[data-favicon]")!.getBoundingClientRect();
  expect(mark.width).toBe(18);
  expect(site.left).toBeGreaterThanOrEqual(box.left);
  expect(mark.left).toBeGreaterThanOrEqual(site.right);
  expect(mark.right).toBeLessThanOrEqual(
    tab.querySelector(".tab-close")!.getBoundingClientRect().left,
  );
});
