import { beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { ChromeMenuItemView, ChromeMenuView } from "$shared/ipc/bindings";
import { uiCommands } from "$domain/ui-commands";
import { tabs } from "$domain/tabs";
import { revision, spaceFixture, tabFixture } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import ChromeMenu from "../components/ChromeMenu.svelte";

const native = vi.hoisted(() => ({
  host: vi.fn(),
  answer: vi.fn(),
  overlay: vi.fn(),
  folder: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    chromeMenuHost: native.host,
    chromeMenuAnswer: native.answer,
    surfaceRimSet: async () => {},
    menuOverlaySet: native.overlay,
    tabsFolder: native.folder,
  });
});

vi.mock("$domain/operations", () => ({
  settle: async (operation: Promise<unknown>) => {
    return { outcome: (await operation) === "deferred" ? "deferred" : "applied" };
  },
}));

const item = (label: string, rest: Partial<ChromeMenuItemView> = {}): ChromeMenuItemView => ({
  kind: "item",
  parent: null,
  label,
  glyph: "reload",
  icon: null,
  site: null,
  accelerator: null,
  checked: null,
  enabled: true,
  danger: false,
  ...rest,
});
const separator = item("", { kind: "separator", glyph: null, enabled: false });
/** A tab's menu, as native builds it. */
const items = [
  item("Reload", { accelerator: "CmdOrCtrl+R" }),
  item("Duplicate", { glyph: "duplicate" }),
  item("Pin Tab", { glyph: "pin", enabled: false }),
  separator,
  item("Close Tab", { glyph: "close", accelerator: "CmdOrCtrl+W" }),
  item("Move to Space", { kind: "submenu", glyph: "space" }),
  item("Work", { glyph: "space", parent: 5 }),
  separator,
  item("Clear This Site's Data…", { glyph: "clear_data", danger: true }),
];

const menu = () => page.getByRole("menu", { name: "Menu" });
const panel = () => menu().element().getBoundingClientRect();
const focused = () => document.activeElement?.textContent?.trim();
const row = (name: string) => page.getByRole("menuitem", { name });
const settled = () => new Promise((done) => setTimeout(done, 60));

let last = 0;
function ask(rest: Partial<ChromeMenuView> = {}) {
  last += 1;
  emitNativeEvent("chromeMenu", { request: last, menu: { x: 60, y: 80, items, ...rest } });
  return last;
}

beforeEach(async () => {
  vi.clearAllMocks();
  document.querySelectorAll("[data-test]").forEach((element) => element.remove());
  native.host.mockResolvedValue(undefined);
  native.answer.mockResolvedValue(undefined);
  native.overlay.mockResolvedValue(undefined);
  await page.viewport(900, 600);
  await settled();
});

async function ready() {
  const screen = await render(ChromeMenu);
  await expect.poll(() => native.host.mock.calls).toEqual([[true]]);
  return screen;
}

async function opened(rest: Partial<ChromeMenuView> = {}) {
  const screen = await ready();
  const request = ask(rest);
  await expect.element(menu()).toBeInTheDocument();
  await expect.poll(() => menu().element().contains(document.activeElement)).toBe(true);
  // Torn down sooner, its outside-press layer would arm in the next test.
  await settled();
  return { screen, request };
}

function field() {
  const input = document.createElement("input");
  input.dataset.test = "";
  input.value = "some words";
  document.body.append(input);
  input.focus();
  input.setSelectionRange(5, 10, "backward");
  const heard: string[] = [];
  for (const type of ["focus", "focusin", "blur", "focusout", "change"])
    input.addEventListener(type, () => heard.push(type));
  return { input, heard };
}

test("it stands at its point and the page is cut to exactly that", async () => {
  const { request } = await opened();
  const box = panel();
  expect([box.left, box.top]).toEqual([60, 80]);
  expect(native.overlay.mock.lastCall).toEqual([
    "solid",
    60,
    80,
    Math.round(box.width),
    Math.round(box.height),
    22,
  ]);
  emitNativeEvent("chromeMenu", { request, menu: null });
  await expect.element(menu()).not.toBeInTheDocument();
  expect(native.overlay.mock.lastCall).toEqual(["closed", 0, 0, 0, 0, 0]);
  expect(native.answer).not.toHaveBeenCalled();
});

for (const at of [
  { x: 895, y: 80 },
  { x: 60, y: 595 },
  { x: 899, y: 599 },
])
  test(`it stays in the window opened at ${at.x}, ${at.y}`, async () => {
    await opened(at);
    const box = panel();
    expect(box.left).toBeGreaterThanOrEqual(8);
    expect(box.top).toBeGreaterThanOrEqual(8);
    expect(box.right).toBeLessThanOrEqual(892);
    expect(box.bottom).toBeLessThanOrEqual(592);
  });

test("a choice goes back as the request and the row's number, once", async () => {
  const { request } = await opened();
  const element = row("Duplicate").element() as HTMLElement;
  await row("Duplicate").click();
  await expect.element(menu()).not.toBeInTheDocument();
  element.click();
  expect(native.answer.mock.calls).toEqual([[request, 1]]);
});

test("a row that is not available cannot be chosen", async () => {
  await opened();
  await expect.element(row("Pin Tab")).toHaveAttribute("aria-disabled", "true");
  (row("Pin Tab").element() as HTMLElement).click();
  await settled();
  expect(native.answer).not.toHaveBeenCalled();
});

test("the keyboard walks past what is unavailable and into the submenu", async () => {
  const { request } = await opened();
  await userEvent.keyboard("{Home}");
  await expect.poll(focused).toContain("Reload");
  await userEvent.keyboard("{ArrowDown}{ArrowDown}");
  await expect.poll(focused).toContain("Close Tab");
  await userEvent.keyboard("{End}");
  await expect.poll(focused).toContain("Clear This Site's Data…");
  await userEvent.keyboard("{ArrowUp}{ArrowRight}{ArrowDown}");
  await expect.poll(focused).toBe("Work");
  await userEvent.keyboard("{Enter}");
  expect(native.answer.mock.calls).toEqual([[request, 6]]);
});

for (const [name, close] of [
  ["Escape", () => userEvent.keyboard("{Escape}")],
  ["the menu key", () => userEvent.keyboard("{ContextMenu}")],
  ["Shift+F10", () => userEvent.keyboard("{Shift>}{F10}{/Shift}")],
  [
    "a press beside it",
    () =>
      document.documentElement.dispatchEvent(
        new PointerEvent("pointerdown", { bubbles: true, button: 0, clientX: 880, clientY: 20 }),
      ),
  ],
  [
    "a scroll beside it",
    () => document.body.dispatchEvent(new WheelEvent("wheel", { bubbles: true })),
  ],
] as const)
  test(`${name} closes it, and the field that had the keyboard never knew`, async () => {
    const { input, heard } = field();
    const { request } = await opened();
    expect(document.activeElement).not.toBe(input);
    await close();
    await expect.element(menu()).not.toBeInTheDocument();
    expect(native.answer.mock.calls).toEqual([[request, null]]);
    await settled();
    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual([
      5,
      10,
      "backward",
    ]);
    expect(heard).toEqual([]);
    input.blur();
    expect(heard).toEqual(["blur", "focusout"]);
  });

test("the keyboard is back before the choice is told", async () => {
  const { input } = field();
  await opened();
  let had: Element | null = null;
  native.answer.mockImplementation(() => {
    had = document.activeElement;
    return Promise.resolve();
  });
  await row("Reload").click();
  expect(had).toBe(input);
});

test("a press on another field only closes the menu, as a system menu's would", async () => {
  const { input, heard } = field();
  const other = document.createElement("input");
  other.dataset.test = "";
  other.style.cssText = "position:fixed;left:600px;top:300px";
  document.body.append(other);
  const { request } = await opened();
  await userEvent.click(other, { force: true });
  await expect.element(menu()).not.toBeInTheDocument();
  await settled();
  expect(native.answer.mock.calls).toEqual([[request, null]]);
  expect(document.activeElement).toBe(input);
  expect(heard).toEqual([]);
});

test("a page taking the keyboard from the menu takes it from the field too", async () => {
  const { heard } = field();
  const { request } = await opened();
  const focus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
  window.dispatchEvent(new FocusEvent("blur"));
  await expect.element(menu()).not.toBeInTheDocument();
  focus.mockRestore();
  expect(native.answer.mock.calls).toEqual([[request, null]]);
  expect(heard).toEqual(["blur", "focusout"]);
});

test("a newer menu replaces the one on screen", async () => {
  const { request } = await opened();
  ask({ x: 200, y: 150, items: [item("Rename")] });
  await expect.element(row("Rename")).toBeInTheDocument();
  await expect.element(row("Duplicate")).not.toBeInTheDocument();
  expect(document.querySelectorAll('[role="menu"]').length).toBe(1);
  expect(panel().left).toBe(200);
  // Late word of the first one does not take the second.
  emitNativeEvent("chromeMenu", { request, menu: null });
  await settled();
  await row("Rename").click();
  expect(native.answer.mock.calls).toEqual([[last, 0]]);
});

test("put away while open, it is closed before native hears it cannot draw", async () => {
  const { screen, request } = await opened();
  const order: unknown[] = [];
  native.answer.mockImplementation((...call) => (order.push(call), Promise.resolve()));
  native.host.mockImplementation((...call) => (order.push(call), Promise.resolve()));
  await screen.unmount();
  expect(order).toEqual([[request, null], [false]]);
});

test("a menu that cannot be drawn is left for native to open", async () => {
  const quiet = vi.spyOn(console, "error").mockImplementation(() => {});
  await ready();
  ask({ items: [item("Reload", { accelerator: 5 as unknown as string })] });
  await expect.poll(() => native.host.mock.calls).toEqual([[true], [false]]);
  expect(native.answer).not.toHaveBeenCalled();
  quiet.mockRestore();
});

for (const mode of ["light", "dark"] as const)
  for (const density of ["compact", "normal", "roomy"] as const)
    test(`it wears the ${mode} theme at ${density} density`, async () => {
      const root = document.documentElement;
      root.dataset.theme = mode;
      root.dataset.density = density;
      try {
        await opened();
        const probe = document.createElement("i");
        probe.style.color = "var(--color-danger)";
        probe.style.background = "var(--color-float)";
        document.body.append(probe);
        const wanted = getComputedStyle(probe);
        expect(getComputedStyle(menu().element()).backgroundColor).toBe(wanted.backgroundColor);
        const danger = row("Clear This Site's Data…").element();
        expect(getComputedStyle(danger).color).toBe(wanted.color);
        probe.remove();
        const icons = [...menu().element().querySelectorAll(".ui-menu-item")].map(
          (line) => line.querySelector(".ui-menu-icon")?.getBoundingClientRect().left,
        );
        expect(new Set(icons).size).toBe(1);
        const hint = row("Reload").element().querySelector(".ui-menu-hint")!;
        expect(hint.textContent).toBe("Ctrl+R");
        await page.screenshot({
          path: `../../../../../target/look/chrome-menu/${mode}-${density}.png`,
        });
      } finally {
        delete root.dataset.theme;
        delete root.dataset.density;
      }
    });

test("a menu draft submits name, color and ordered ids together only on confirmation", async () => {
  await tabs.init();
  await uiCommands.init();
  try {
    const space = spaceFixture("home", "Home");
    const ids = ["b", "a"];
    emitNativeEvent("itemsChanged", {
      projection_revision: revision(Date.now()),
      profile: null,
      spaces: [space],
      active_space_id: space.id,
      nodes: ids.map((id) => ({
        id,
        parent_id: null,
        section: "today",
        kind: { type: "tab", tab_id: id },
      })),
      tabs: ids.map((id) => tabFixture({ id, title: id })),
      active: "a",
      split_group: null,
    });
    const open = () => emitNativeEvent("uiCommand", "tab.folder.draft:" + JSON.stringify(ids));
    open();
    await ready();
    const name = page.getByRole("textbox", { name: "New folder" });
    await expect.element(name).toHaveFocus();
    await userEvent.keyboard("{Escape}");
    await expect.poll(() => tabs.folderDraft()).toBeNull();
    expect(native.folder).not.toHaveBeenCalled();
    await settled();
    open();
    await expect.element(name).toHaveFocus();
    await name.fill("  ");
    await userEvent.keyboard("{Enter}");
    await expect.element(name).toHaveAttribute("aria-invalid", "true");
    await page.getByRole("button", { name: "Blue", exact: true }).click();
    expect(native.folder).not.toHaveBeenCalled();
    await name.fill("  Studio  ");
    if (import.meta.env.VITE_FOLIO_SHOTS)
      await page.screenshot({
        element: page.getByRole("menu", { name: "New folder" }).element(),
        path: import.meta.env.VITE_FOLIO_SHOTS + "/draft.png",
      });
    const editorWidth = page
      .getByRole("menu", { name: "New folder" })
      .element()
      .getBoundingClientRect().width;
    native.folder.mockRejectedValueOnce(new Error("transport"));
    await userEvent.keyboard("{Enter}");
    await expect.element(page.getByRole("alert")).toBeVisible();
    expect(
      page.getByRole("menu", { name: "New folder" }).element().getBoundingClientRect().width,
    ).toBe(editorWidth);
    expect(tabs.folderDraft()?.ids).toEqual(ids);
    expect(native.folder).toHaveBeenCalledExactlyOnceWith({
      action: "group",
      tabs: ids,
      name: "Studio",
      color: "blue",
    });
    native.folder.mockClear();
    if (import.meta.env.VITE_FOLIO_SHOTS)
      await page.screenshot({
        element: page.getByRole("menu", { name: "New folder" }).element(),
        path: import.meta.env.VITE_FOLIO_SHOTS + "/draft-refusal.png",
      });
    await name.fill("  Studio  ");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => native.folder.mock.calls)
      .toEqual([[{ action: "group", tabs: ids, name: "Studio", color: "blue" }]]);
    await expect.poll(() => tabs.folderDraft()).toBeNull();
  } finally {
    tabs.dispose();
    uiCommands.dispose();
  }
});

test("a deferred single-tab draft waits for the matching new parent", async () => {
  await tabs.init();
  try {
    await ready();
    const space = spaceFixture("home", "Home");
    let sequence = Date.now();
    function publish(parent: string | null, color: string | null) {
      emitNativeEvent("itemsChanged", {
        projection_revision: revision(++sequence),
        profile: null,
        spaces: [space],
        active_space_id: space.id,
        nodes: [
          {
            id: "old",
            section: "today",
            parent_id: null,
            kind: { type: "folder", name: "Studio", collapsed: false },
          },
          ...(parent === "new"
            ? [
                {
                  id: "new",
                  section: "today" as const,
                  parent_id: null,
                  kind: {
                    type: "folder" as const,
                    name: "Studio",
                    collapsed: false,
                    appearance: { color, show_title: true },
                  },
                },
              ]
            : []),
          { id: "a", section: "today", parent_id: parent, kind: { type: "tab", tab_id: "a" } },
        ],
        tabs: [tabFixture({ id: "a", title: "Design" })],
        active: "a",
        split_group: null,
      });
    }
    publish(null, null);
    tabs.beginFolderDraft(["a"]);
    const name = page.getByRole("textbox", { name: "New folder" });
    await expect.element(name).toHaveFocus();
    await name.fill("Studio");
    native.folder.mockResolvedValueOnce("deferred");
    await userEvent.keyboard("{Enter}");
    await expect.element(name).toHaveAttribute("readonly");
    expect(native.folder).toHaveBeenCalledExactlyOnceWith({
      action: "group",
      tabs: ["a"],
      name: "Studio",
      color: null,
    });
    publish("old", null);
    await settled();
    expect(tabs.folderDraft()?.ids).toEqual(["a"]);
    publish("new", "blue");
    await settled();
    expect(tabs.folderDraft()?.ids).toEqual(["a"]);
    publish("new", null);
    await expect.poll(() => tabs.folderDraft()).toBeNull();
    expect(native.folder).toHaveBeenCalledTimes(1);
  } finally {
    tabs.dispose();
  }
});

async function newFolder() {
  const prior = field().input;
  const space = spaceFixture("space-1", "Today");
  await tabs.init();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(Date.now()),
    profile: null,
    spaces: [space],
    active_space_id: space.id,
    nodes: [
      {
        id: "study",
        section: "today",
        parent_id: null,
        kind: { type: "folder", name: "New folder", collapsed: false },
      },
    ],
    tabs: [],
    active: null,
    split_group: null,
  });
  const { request } = await opened({
    folder_editor: "study",
    items: [item("New Tab in Group", { glyph: "new_tab" })],
  });
  return { request, prior, name: page.getByRole("textbox", { name: "Rename Folder" }) };
}

test("the new group menu starts in the selected name and offers colors without closing", async () => {
  try {
    const { request, prior, name } = await newFolder();
    await expect.element(name).toHaveFocus();
    expect((name.element() as HTMLInputElement).selectionEnd).toBe("New folder".length);
    await userEvent.keyboard("{Tab}");
    await expect.element(page.getByRole("button", { name: "No Color", exact: true })).toHaveFocus();
    await userEvent.keyboard("{Shift>}{Tab}{/Shift}");
    await expect.element(name).toHaveFocus();
    await name.fill("Archive");
    await userEvent.keyboard("{Enter}");
    await expect
      .poll(() => native.folder.mock.calls)
      .toEqual([[{ action: "rename", folder: "study", name: "Archive" }]]);
    await page.getByRole("button", { name: "Blue", exact: true }).click();
    await expect
      .poll(() => native.folder.mock.calls.at(-1))
      .toEqual([{ action: "set_color", folder: "study", color: "blue" }]);
    await expect.element(menu()).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect.element(menu()).not.toBeInTheDocument();
    await expect.poll(() => document.activeElement).toBe(prior);
    expect(native.answer.mock.calls).toEqual([[request, null]]);
  } finally {
    tabs.dispose();
  }
});

test("unsaved group name is discarded by clicking outside", async () => {
  try {
    const { name, request } = await newFolder();
    await name.fill("Discard me");
    document.documentElement.dispatchEvent(
      new PointerEvent("pointerdown", {
        bubbles: true,
        button: 0,
        clientX: 880,
        clientY: 20,
      }),
    );
    await expect.element(menu()).not.toBeInTheDocument();
    expect(native.folder).not.toHaveBeenCalled();
    expect(native.answer.mock.calls).toEqual([[request, null]]);
  } finally {
    tabs.dispose();
  }
});

test("a folder's colours are walked with the arrows and picked by their number", async () => {
  const { request } = await opened({
    items: [
      item("Rename", { glyph: "rename" }),
      item("Folder Color", { kind: "swatches", glyph: null }),
      item("No Color", { parent: 1, checked: false }),
      item("Red", { parent: 1, checked: true }),
      item("Blue", { parent: 1, checked: false }),
      item("Close", { glyph: "close" }),
    ],
  });
  const swatch = (name: string) => page.getByRole("menuitemradio", { name });
  await expect.element(swatch("Red")).toHaveAttribute("aria-checked", "true");
  const tops = ["No Color", "Red", "Blue"].map(
    (name) => swatch(name).element().getBoundingClientRect().top,
  );
  expect(new Set(tops).size).toBe(1);
  await userEvent.keyboard("{ArrowDown}{ArrowDown}");
  await expect.element(swatch("No Color")).toHaveFocus();
  await userEvent.keyboard("{ArrowRight}{ArrowRight}");
  await expect.element(swatch("Blue")).toHaveFocus();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.answer.mock.calls).toEqual([[request, 4]]);
});
