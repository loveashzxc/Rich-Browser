import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { uiCommands } from "$domain/ui-commands";
import { surface } from "$domain/surface";
import * as sidebar from "$session/sidebar-mode.svelte";
import TabRail from "../components/TabRail.svelte";
import * as requests from "../lib/space-requests.svelte";
import { sidebarTree } from "../lib/sidebar-model";

const switched = vi.hoisted((): string[] => []);
const openTab = vi.hoisted(() => vi.fn());
const changeFolder = vi.hoisted(() => vi.fn());
let projection = 7;

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const ok = async () => ({ accepted: true, operation_id: null });
  return mockBindings({
    tabsBootstrap: async () => {},
    tabsOpen: openTab.mockImplementation(ok),
    tabsFolder: changeFolder.mockImplementation(ok),
    sidebarSetHidden: async () => {},
    surfaceRimSet: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    settingSet: ok,
    settingGet: async () => null,
    spacesStep: ok,
    spacesSwitch: async (id: string) => {
      switched.push(id);
      return { accepted: true, operation_id: null };
    },
    keymapEntries: async () => [],
  });
});

afterEach(() => {
  openTab.mockClear();
  changeFolder.mockClear();
  switched.length = 0;
  sidebar.setMode("default");
  tabs.dispose();
  uiCommands.dispose();
  surface.dispose();
  requests.take();
});

async function rail() {
  await page.viewport(420, 700);
  await tabs.init();
  await uiCommands.init();
  const open = [tabFixture({ id: "a", title: "Alpha" })];
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++projection),
    profile: { id: "p", name: "Personal", kind: "default" },
    spaces: [spaceFixture("home", "Home"), spaceFixture("studio", "Studio")],
    active_space_id: "home",
    nodes: [{ id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } }],
    tabs: open,
    active: "a",
    split_group: null,
  });
  sidebar.setMode("compact");
  return render(TabRail, { entries: open, onSelect: () => {} });
}

test("the spaces button leads the rail and the new tab button follows the last tab", async () => {
  const screen = await rail();
  const buttons = [...screen.container.querySelectorAll<HTMLElement>(".rail-item")];
  expect(buttons[0]!.classList.contains("rail-spaces")).toBe(true);
  expect(buttons.at(-1)!.classList.contains("rail-new")).toBe(true);
  expect(screen.container.querySelectorAll(".rail-new")).toHaveLength(1);
  // The rail's list ends with the new-tab row, after the one tab.
  const rows = [...screen.container.querySelectorAll(".rail-list > li")];
  expect(rows.at(-1)!.querySelector(".rail-new")).not.toBeNull();
  expect(rows).toHaveLength(2);
});

test("the compact Browse rail keeps folders and hides their inactive descendants", async () => {
  const child = tabFixture({ id: "c", title: "Hidden tab" });
  const other = tabFixture({ id: "o", title: "Outside" });
  const entries = [child, other];
  const tree = sidebarTree(
    [
      {
        id: "folder",
        parent_id: null,
        section: "today",
        kind: { type: "folder", name: "Study", collapsed: true },
      },
      { id: "c", parent_id: "folder", section: "today", kind: { type: "tab", tab_id: "c" } },
      { id: "o", parent_id: null, section: "today", kind: { type: "tab", tab_id: "o" } },
    ],
    entries,
  );
  const screen = await render(TabRail, { entries, treeEntries: tree.today, onSelect: () => {} });
  await expect
    .element(screen.getByRole("button", { name: "Study · 1" }))
    .toHaveAttribute("aria-expanded", "false");
  await expect
    .element(screen.getByRole("button", { name: "Hidden tab", exact: true }))
    .not.toBeInTheDocument();
  await screen.getByRole("button", { name: "Study · 1" }).click();
  expect(changeFolder).toHaveBeenCalledExactlyOnceWith({
    action: "set_collapsed",
    folder: "folder",
    collapsed: false,
  });
  await expect
    .element(screen.getByRole("button", { name: "Study · 1" }))
    .toHaveAttribute("aria-expanded", "false");
});

test("the compact rail shows a folded split partner and leaves its sibling hidden", async () => {
  await tabs.init();
  const entries = [
    tabFixture({ id: "p", title: "Pinned" }),
    tabFixture({ id: "b", title: "Partner" }),
    tabFixture({ id: "c", title: "Unrelated" }),
  ];
  const tree = sidebarTree(
    [
      { id: "p", parent_id: null, section: "pinned", kind: { type: "tab", tab_id: "p" } },
      {
        id: "work",
        parent_id: null,
        section: "today",
        kind: { type: "folder", name: "Work", collapsed: true },
      },
      { id: "b", parent_id: "work", section: "today", kind: { type: "tab", tab_id: "b" } },
      { id: "c", parent_id: "work", section: "today", kind: { type: "tab", tab_id: "c" } },
    ],
    entries,
  );
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++projection),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: [...tree.pinned, ...tree.today].map((entry) => entry.node),
    tabs: entries,
    active: "p",
    split_group: { members: ["b", "p"] },
  });
  const screen = await render(TabRail, {
    entries,
    treeEntries: [...tree.pinned, ...tree.today],
    onSelect: () => {},
  });
  await expect
    .element(screen.getByRole("button", { name: "Work · 2" }))
    .toHaveAttribute("aria-expanded", "false");
  await expect.element(screen.getByRole("button", { name: "Partner — Split group" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Unrelated" }).query()).toBeNull();
  expect(
    [...screen.container.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")].map((row) => [
      row.dataset.zephiumTabId,
      row.dataset.splitMark,
    ]),
  ).toEqual([
    ["p", "detached"],
    ["b", "detached"],
  ]);
  expect(screen.container.querySelectorAll(".split-badge")).toHaveLength(2);
});

test("middle-click opens a tab below the compact rail without activating its controls", async () => {
  const screen = await rail();
  screen.container.style.cssText = "display:flex;flex-direction:column;block-size:480px";
  const background = screen.container.querySelector<HTMLElement>(".rail-scroller")!;
  await userEvent.click(background, {
    button: "middle",
    position: { x: 24, y: background.clientHeight - 20 },
  });
  expect(openTab).toHaveBeenCalledOnce();
  await userEvent.click(screen.getByRole("button", { name: "New tab" }), { button: "middle" });
  expect(openTab).toHaveBeenCalledOnce();
});

test("the spaces button opens a stack beside the rail and switching happens there", async () => {
  const screen = await rail();
  expect(screen.container.querySelector(".rail-spaces .space-glyph")).toBeNull();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  expect(sidebar.isCompact()).toBe(true);
  expect(requests.pending()).toBeNull();
  await screen.getByRole("menuitem", { name: "Studio" }).click();
  expect(switched).toEqual(["studio"]);
  expect(sidebar.isCompact()).toBe(true);
});

test("New Space and Edit from the stack open the column in place", async () => {
  const screen = await rail();
  await screen.getByRole("button", { name: "Spaces — Home" }).click();
  await screen.getByRole("menuitem", { name: "New Space" }).click();
  expect(requests.pending()?.kind).toBe("new");
  expect(sidebar.isCompact()).toBe(false);
});

test("the full flow opens the column in place and hands the rail back when it is done", async () => {
  await rail();
  expect(sidebar.isCompact()).toBe(true);
  requests.openInColumn("list");
  expect(sidebar.isCompact()).toBe(false);
  const asked = requests.pending();
  expect(asked?.kind).toBe("list");
  // The flow dismissing is what releases the column.
  asked?.release?.();
  expect(sidebar.isCompact()).toBe(true);
});

test("New Space from the menu bar asks for it in the column, not in a panel beside the rail", async () => {
  await rail();
  emitNativeEvent("uiCommand", "space.new");
  await vi.waitFor(() => expect(requests.pending()?.kind).toBe("new"));
  expect(sidebar.isCompact()).toBe(false);
});

test("a pair in the compact rail shares one contour and says which side each tab is on", async () => {
  await tabs.init();
  const entries = ["a", "b", "c"].map((id) => tabFixture({ id, title: id }));
  const tree = sidebarTree(
    entries.map(({ id }) => ({
      id,
      parent_id: null,
      section: "today" as const,
      kind: { type: "tab" as const, tab_id: id },
    })),
    entries,
  );
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++projection),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: tree.today.map((entry) => entry.node),
    tabs: entries,
    active: "a",
    split_group: { members: ["a", "b"] },
  });
  const { container } = await render(TabRail, {
    entries,
    treeEntries: tree.today,
    onSelect: () => {},
  });
  const rows = [...container.querySelectorAll<HTMLElement>("[data-zephium-tab-id]")];
  expect(rows.map((row) => row.dataset.splitMark)).toEqual(["start", "end", undefined]);
  const [first, second, third] = rows.map((row) => row.getBoundingClientRect());
  expect(first!.width).toBe(third!.width);
  expect(second!.height).toBe(third!.height);
  expect(rows[0]!.querySelector(".rail-item")!.getBoundingClientRect().width).toBe(
    first!.width - 4,
  );
  expect(container.querySelectorAll(".split-badge")).toHaveLength(2);
  if (import.meta.env.VITE_FOLIO_SHOTS)
    await page.screenshot({
      path: import.meta.env.VITE_FOLIO_SHOTS + "/rail-joined.png",
      element: container,
    });
});
