import "$styles/global.css";
import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { chromeMenu } from "$domain/chrome-menu";
import { loadMenus } from "$features/menus";
import * as toolHost from "$session/tools.svelte";
import * as tabLayout from "$session/tab-layout.svelte";
import type { SearchContext, SearchResult, TabView } from "$shared/ipc/bindings";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import Shell from "../Shell.svelte";

// The list under the address field, in the shell it hangs from: over a site,
// over a blank tab, in both tab layouts.

const native = vi.hoisted(() => ({
  layout: "horizontal" as "horizontal" | "vertical",
  sessions: 0,
  context: vi.fn(),
  search: vi.fn(async (_query: string, _context: SearchContext) => true),
  run: vi.fn(),
  cancel: vi.fn(async (_context: SearchContext) => true),
  navigate: vi.fn(),
  clipboard: vi.fn(),
  panel: vi.fn(async (..._cut: unknown[]) => undefined),
  menu: vi.fn(async (..._cut: unknown[]) => undefined),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    addressSearchContext: native.context,
    addressSearch: native.search,
    addressRun: native.run,
    addressCancel: native.cancel,
    newtabSearchContext: async () => null,
    newtabCancel: async () => true,
    tabsNavigate: native.navigate,
    clipboardText: native.clipboard,
    surfaceRimSet: async () => {},
    panelOverlaySet: native.panel,
    menuOverlaySet: native.menu,
    chromeMenuHost: async () => {},
    chromeMenuAnswer: async () => {},
    pageMenuHost: async () => {},
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: async () => ({ accepted: true, operation_id: null }),
    pageFind: async () => true,
    runCommand: async () => ({ accepted: true, operation_id: null }),
    sidebarSetWidth: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    tabLayoutSet: async () => {},
    historyCall: (async () => ({ kind: "page", visits: [], next: null })) as never,
    downloadCall: (async () => ({
      kind: "page",
      entries: [],
      next: null,
      supported: true,
      cleanup: { running: false, error: null },
    })) as never,
    profilesGet: async () => ({ status: "error", data: null }) as never,
    webExtensionList: async () => ({ status: "ok", data: [] }) as never,
    searchShortcutDefaults: async () => [
      {
        id: "youtube",
        name: "YouTube",
        keywords: ["yt"],
        domain: "youtube.com",
        enabled: true,
        search_url: "https://youtube.com/?q={query}",
        home_url: "https://youtube.com/",
        suggestions: null,
      },
    ],
    settingGet: async (key: string) => (key === "ui.tab-layout" ? native.layout : null),
    settingSet: async (key: string, value: string) => {
      if (key === "ui.tab-layout") native.layout = value as typeof native.layout;
      return { accepted: true, operation_id: null };
    },
  });
});

const SITE = "https://www.wikipedia.org/wiki/Premium";
let clock = Date.now();
const stamp = () => revision((clock += 1));

beforeEach(() => {
  native.layout = "horizontal";
  native.context.mockImplementation(async (tab: string | null) => ({
    window_id: "window",
    profile_id: "profile",
    space_id: "space",
    session_id: `address:${tab ?? "none"}:${(native.sessions += 1)}`,
    request_id: "",
  }));
  native.run.mockResolvedValue({ accepted: true, operation_id: null });
  native.navigate.mockResolvedValue({ accepted: true, operation_id: null });
});
afterEach(() => {
  surface.dispose();
  tabs.dispose();
  tabLayout.dispose();
  preferences.dispose();
  chromeMenu.dispose();
  document.documentElement.dataset.theme = "";
  vi.clearAllMocks();
});

function show(active: string, url = SITE, change: Partial<TabView> = {}) {
  const all = [
    tabFixture({ id: "a", projection_revision: stamp(), url, ...change }),
    tabFixture({ id: "b", projection_revision: stamp(), title: "Other", url: "https://b.test/" }),
  ];
  emitNativeEvent("itemsChanged", {
    projection_revision: stamp(),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: all.map((tab) => ({
      id: tab.id,
      parent_id: null,
      section: "today" as const,
      kind: { type: "tab" as const, tab_id: tab.id },
    })),
    tabs: all,
    active,
    split_group: null,
  });
  flushSync();
}

async function shell(url = SITE, width = 1366, height = 768) {
  await page.viewport(width, height);
  await surface.init();
  await tabs.init();
  await preferences.init();
  await chromeMenu.init();
  show("a", url);
  await render(Shell);
  tabLayout.adopt();
  await tabLayout.init();
  flushSync();
  await expect.poll(address).not.toBeNull();
  // A blank tab's own search takes the keyboard when it lands.
  if (!url)
    await expect
      .poll(() => document.activeElement?.closest(".newtab"), { timeout: 5000 })
      .toBeTruthy();
}

const address = () => document.querySelector<HTMLInputElement>("[data-zephium-address]")!;
const list = () => document.querySelector<HTMLElement>("#address-suggestions");
const sheet = () => list()?.parentElement ?? null;
const option = (name: RegExp) => page.getByRole("option", { name });
const pause = (ms = 150) => new Promise((done) => setTimeout(done, ms));

const typed = (query: string): SearchResult => ({
  kind: "search",
  title: query,
  detail: "Google",
  icon: null,
  action: { type: "OpenUrl", url: `https://google.test/?q=${encodeURIComponent(query)}` },
});
const suggestion = (title: string): SearchResult => ({
  ...typed(title),
  kind: "suggestion",
});
const tab = (id: string, title: string): SearchResult => ({
  kind: "tab",
  title,
  detail: "b.test",
  icon: null,
  action: { type: "ActivateTab", id },
});
const visit = (title: string, url: string): SearchResult => ({
  kind: "history",
  title,
  detail: url,
  icon: null,
  action: { type: "OpenUrl", url },
});
const some = (query: string) => [
  typed(query),
  suggestion(`${query} design`),
  tab("b", `${query} board`),
  visit(`${query} files`, "https://figma.com/files"),
];

async function asked(query: string): Promise<SearchContext> {
  await vi.waitFor(() => expect(native.search.mock.calls.at(-1)?.[0]).toBe(query), {
    timeout: 4000,
  });
  return native.search.mock.calls.at(-1)![1];
}
function answer(query: string, context: SearchContext, results = some(query), pending = false) {
  emitNativeEvent("searchChanged", { context, query, results, completion: null, pending });
  flushSync();
}
/** Types into the field from its resting state and has native answer. */
async function open(query = "fig") {
  native.search.mockClear();
  await userEvent.click(address());
  address().select();
  await userEvent.keyboard(query);
  const context = await asked(query);
  answer(query, context);
  await expect.poll(list).not.toBeNull();
  return context;
}
const closed = (context: SearchContext) =>
  vi.waitFor(() => {
    expect(list()).toBeNull();
    expect(native.cancel).toHaveBeenCalledWith(context);
  });

test("taking the keyboard shows the whole address and asks for nothing", async () => {
  await shell();
  await userEvent.click(address());
  await expect.poll(() => address().value).toBe(SITE);
  await userEvent.keyboard("{ArrowDown}{ArrowRight}");
  await pause();
  expect(native.context).not.toHaveBeenCalled();
  expect(native.search).not.toHaveBeenCalled();
  expect(list()).toBeNull();
  expect(address().getAttribute("aria-expanded")).toBe("false");
});

test.each([SITE, ""])("typing over %j lists what was typed and the rest", async (url) => {
  await shell(url);
  await open();
  expect(native.context).toHaveBeenCalledExactlyOnceWith("a");
  expect([...list()!.querySelectorAll('[role="option"]')].length).toBe(4);
  // Nothing is completed and nothing is chosen for the person.
  expect(address().value).toBe("fig");
  expect(list()!.querySelector('[aria-selected="true"]')).toBeNull();
  const field = page.getByRole("combobox", { name: "Address and search" });
  await expect.element(field).toHaveAttribute("aria-expanded", "true");
  await expect.element(field).toHaveAttribute("aria-controls", "address-suggestions");
  expect(address().hasAttribute("aria-activedescendant")).toBe(false);
});

test("the list puts a floating tool panel away and leaves the typing where it is", async () => {
  await shell();
  toolHost.open("history", address());
  await expect.poll(() => document.querySelector(".folio-panel"), { timeout: 3000 }).not.toBeNull();
  await open("fig");
  await expect.poll(() => document.querySelector(".folio-panel"), { timeout: 3000 }).toBeNull();
  expect(toolHost.activePanel()).toBeNull();
  expect(document.activeElement).toBe(address());
  expect(address().value).toBe("fig");
  expect(list()).not.toBeNull();
});

test("the arrows aim, the screen reader is told, and Enter opens that row", async () => {
  await shell();
  const context = await open();
  await userEvent.keyboard("{ArrowDown}{ArrowDown}");
  await expect
    .poll(() => address().getAttribute("aria-activedescendant"))
    .toBe("address-suggestions-option-1");
  expect(
    document.getElementById("address-suggestions-option-1")!.getAttribute("aria-selected"),
  ).toBe("true");
  expect(address().value).toBe("fig");
  await userEvent.keyboard("{Enter}");
  await vi.waitFor(() =>
    expect(native.run).toHaveBeenCalledExactlyOnceWith(suggestion("fig design").action, context),
  );
  expect(native.navigate).not.toHaveBeenCalled();
  await expect.poll(() => document.activeElement === address()).toBe(false);
  expect(list()).toBeNull();
  // Native ended the session with the row; there is nothing left to cancel.
  expect(native.cancel).not.toHaveBeenCalledWith(context);
});

test("stepping back off the first row leaves Enter to what was typed", async () => {
  await shell();
  await open();
  await userEvent.keyboard("{ArrowDown}{ArrowUp}");
  await expect.poll(() => list()!.querySelector('[aria-selected="true"]')).toBeNull();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.navigate.mock.calls).toEqual([["a", "fig"]]);
  expect(native.run).not.toHaveBeenCalled();
});

test("Enter before any answer goes at once, and the late answer opens nothing", async () => {
  await shell();
  await userEvent.click(address());
  await userEvent.keyboard("figma");
  const context = await asked("figma");
  expect(list()).toBeNull();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.navigate.mock.calls).toEqual([["a", "figma"]]);
  await vi.waitFor(() => expect(native.cancel).toHaveBeenCalledWith(context));
  answer("figma", context);
  await pause();
  expect(list()).toBeNull();
});

test("only the newest answer of this field's own session is shown", async () => {
  await shell();
  const first = await open("fig");
  await userEvent.keyboard("ma");
  const second = await asked("figma");
  answer("fig", first, [typed("stale")]);
  answer("figma", { ...second, session_id: "newtab:a:1" }, [typed("foreign")]);
  answer("figma", { ...second, profile_id: "other" }, [typed("foreign")]);
  await pause();
  expect(list()!.textContent).not.toMatch(/stale|foreign/u);
  answer("figma", second);
  await expect.element(option(/figma design/u)).toBeInTheDocument();
});

test("a row is pressed without the field losing the keyboard first", async () => {
  await shell();
  const context = await open();
  let left = false;
  address().addEventListener("blur", () => (left = native.run.mock.calls.length === 0));
  await option(/fig board/u).click();
  expect(left).toBe(false);
  expect(native.run).toHaveBeenCalledExactlyOnceWith({ type: "ActivateTab", id: "b" }, context);
  await expect.poll(list).toBeNull();
});

test("a pointer resting on a row does not decide what Enter does", async () => {
  await shell();
  await open();
  await option(/fig files/u).hover();
  await expect.element(option(/fig files/u)).toHaveAttribute("aria-selected", "true");
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.navigate.mock.calls).toEqual([["a", "fig"]]);
  expect(native.run).not.toHaveBeenCalled();
});

test("a refused row says so in the field and keeps what was typed", async () => {
  native.run.mockResolvedValue({ accepted: false, operation_id: null });
  await shell();
  await open();
  await userEvent.keyboard("{ArrowDown}{Enter}");
  await expect.poll(() => address().getAttribute("aria-invalid")).toBe("true");
  expect(address().value).toBe("fig");
  expect(document.activeElement).toBe(address());
});

test("Escape closes the list first and ends the edit second", async () => {
  await shell();
  const context = await open();
  await userEvent.keyboard("{Escape}");
  await closed(context);
  expect(document.activeElement).toBe(address());
  expect(address().value).toBe("fig");
  await userEvent.keyboard("m");
  const next = await asked("figm");
  expect(next.session_id).not.toBe(context.session_id);
  answer("figm", next);
  await expect.poll(list).not.toBeNull();
  await userEvent.keyboard("{Escape}");
  await expect.poll(list).toBeNull();
  await userEvent.keyboard("{Escape}");
  await expect.poll(() => document.activeElement === address()).toBe(false);
  await expect.poll(() => address().value).toBe("www.wikipedia.org");
});

test("pressing elsewhere, the page taking focus, scrolling it and moving on all close it", async () => {
  await shell();
  let context = await open();
  document
    .querySelector(".stage-column")!
    .dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await closed(context);

  context = await open();
  window.dispatchEvent(new FocusEvent("blur"));
  await closed(context);

  context = await open();
  emitNativeEvent("chromeMenu", { request: 0, menu: null });
  await closed(context);
  expect(document.activeElement).toBe(address());

  context = await open();
  show("b");
  await closed(context);
  answer("fig", context);
  await pause();
  expect(list()).toBeNull();
});

test("the page changing its title or address under the list leaves it be", async () => {
  await shell();
  const context = await open();
  show("a", "https://www.wikipedia.org/wiki/Next", { title: "Next" });
  await pause();
  expect(list()).not.toBeNull();
  expect(native.cancel).not.toHaveBeenCalledWith(context);
});

test("switching the layout closes it", async () => {
  await shell();
  const context = await open();
  await preferences.set("ui.tab-layout", "vertical");
  tabLayout.adopt();
  await closed(context);
});

test("a word being composed is asked about once, when it is whole", async () => {
  await shell();
  await userEvent.click(address());
  const input = address();
  const compose = (text: string) => {
    input.value = text;
    input.dispatchEvent(new InputEvent("input", { bubbles: true, isComposing: true }));
  };
  input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
  compose("に");
  compose("にほ");
  await pause();
  expect(native.search).not.toHaveBeenCalled();
  compose("日本");
  input.dispatchEvent(new CompositionEvent("compositionend", { bubbles: true, data: "日本" }));
  const context = await asked("日本");
  expect(native.search).toHaveBeenCalledOnce();
  answer("日本", context);
  await expect.poll(list).not.toBeNull();
  // The Enter that commits another word is the input method's.
  input.dispatchEvent(
    new KeyboardEvent("keydown", { key: "ArrowDown", keyCode: 229, bubbles: true }),
  );
  await pause(50);
  expect(input.hasAttribute("aria-activedescendant")).toBe(false);
});

test("fast typing is one question, and an emptied field has none", async () => {
  await shell();
  const context = await open("f");
  const before = native.search.mock.calls.length;
  const input = address();
  for (const value of ["fi", "fig", "figm", "figma"]) {
    input.value = value;
    input.dispatchEvent(new InputEvent("input", { bubbles: true }));
  }
  const last = await asked("figma");
  expect(native.search.mock.calls.length).toBe(before + 1);
  expect(last.session_id).toBe(context.session_id);
  answer("figma", last);
  await userEvent.fill(input, "");
  await closed(last);
  expect(document.activeElement).toBe(input);
});

test("a text too long to search is still the field's to send", async () => {
  await shell();
  const long = "я".repeat(3000);
  await userEvent.click(address());
  await userEvent.fill(address(), long);
  await pause(300);
  expect(native.search).not.toHaveBeenCalled();
  expect(list()).toBeNull();
  await userEvent.keyboard("{Enter}");
  await expect.poll(() => native.navigate.mock.calls).toEqual([["a", long]]);
});

test("a site keyword keeps its place and its Backspace", async () => {
  await shell();
  await userEvent.click(address());
  await userEvent.keyboard("yt cats");
  const context = await asked("yt cats");
  answer("yt cats", context, [{ ...typed("cats"), detail: "YouTube" }]);
  await expect.element(page.getByRole("combobox", { name: "Search YouTube" })).toBeVisible();
  await expect.element(option(/cats/u)).toBeInTheDocument();
  await userEvent.fill(address(), "yt ");
  await userEvent.keyboard("{Backspace}");
  await expect.poll(() => address().value).toBe("");
  await expect.poll(list).toBeNull();
});

test("find in the page takes the field and the list goes", async () => {
  await shell();
  const context = await open();
  const { findInPage } = await import("$features/address");
  findInPage.show("a");
  await closed(context);
  findInPage.hide();
});

test("the field's own menu stands over the list, and each keeps its cut", async () => {
  await shell();
  await render((await loadMenus()).default, { onsearchsettings: () => {} });
  await open();
  await pause(300);
  native.panel.mockClear();
  await userEvent.click(address(), { button: "right" });
  const menu = page.getByRole("menu", { name: "Menu" });
  await expect.element(menu).toBeInTheDocument();
  await expect.poll(() => native.menu.mock.calls.at(-1)?.[0]).toBe("solid");
  expect(list()).not.toBeNull();
  expect(native.panel.mock.calls.every((call) => call[0] === "solid")).toBe(true);
  const box = menu.element().getBoundingClientRect();
  const over = document.elementFromPoint(box.left + box.width / 2, box.bottom - 12);
  expect(menu.element().contains(over)).toBe(true);
  await userEvent.keyboard("{Escape}");
  await expect.element(menu).not.toBeInTheDocument();
  expect(list()).not.toBeNull();
  expect(document.activeElement).toBe(address());
  expect(native.panel.mock.calls.every((call) => call[0] === "solid")).toBe(true);
});

test("paste and go does not wait for the list", async () => {
  native.clipboard.mockResolvedValue("example.com/a");
  await shell();
  await render((await loadMenus()).default, { onsearchsettings: () => {} });
  await userEvent.click(address(), { button: "right" });
  await page.getByRole("menuitem", { name: "Paste and Go" }).click();
  await expect.poll(() => native.navigate.mock.calls).toEqual([["a", "example.com/a"]]);
  await pause();
  expect(list()).toBeNull();
});

test("a page request waits for the list and then has the cut again", async () => {
  await shell();
  const context = await open();
  await pause(300);
  const cut = () => native.panel.mock.calls.at(-1)!;
  const own = cut();
  show("a", SITE, {
    page_request: { kind: "popup", url: "https://popup.test/" } as never,
    page_request_serial: 1,
  });
  await pause(400);
  expect(cut()).toEqual(own);
  await userEvent.keyboard("{Escape}");
  await closed(context);
  await pause(400);
  expect(cut()[0]).toBe("solid");
  expect(cut()).not.toEqual(own);
});

for (const layout of ["horizontal", "vertical"] as const)
  for (const [width, height] of [
    [1024, 640],
    [1366, 768],
    [2560, 1305],
  ] as const)
    for (const url of [SITE, ""])
      test(`the list stands whole under the field: ${layout}, ${width}, ${url ? "site" : "new tab"}`, async () => {
        native.layout = layout;
        document.documentElement.dataset.theme = layout === "horizontal" ? "dark" : "light";
        await shell(url, width, height);
        await open();
        await pause(500);
        const at = sheet()!.getBoundingClientRect();
        const field = document.querySelector(".address-field")!.getBoundingClientRect();
        expect(at.width).toBeCloseTo(Math.min(width - 24, Math.max(350, field.width)), 0);
        expect(Math.abs(at.left + at.width / 2 - (field.left + field.width / 2))).toBeLessThan(1);
        expect(at.top - field.bottom).toBeCloseTo(8, 0);
        expect(at.left).toBeGreaterThanOrEqual(12);
        expect(at.right).toBeLessThanOrEqual(width - 12);
        expect(at.bottom).toBeLessThanOrEqual(height - 12);
        // Every row is on top of what is under it, and native cuts just this.
        for (const row of list()!.querySelectorAll('[role="option"]')) {
          const box = row.getBoundingClientRect();
          const hit = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2);
          expect(row.contains(hit)).toBe(true);
        }
        expect(native.panel.mock.calls.at(-1)).toEqual([
          "solid",
          ...[at.left, at.top, at.width, at.height].map(Math.round),
          19,
        ]);
        await page.screenshot({
          path: `../../../../../target/look/premium/address-${layout}-${width}-${url ? "site" : "newtab"}.png`,
        });
      });

test("a long list stays inside a low window and scrolls to the row aimed at", async () => {
  await shell(SITE, 1024, 360);
  await userEvent.click(address());
  await userEvent.keyboard("fig");
  const context = await asked("fig");
  answer(
    "fig",
    context,
    Array.from({ length: 14 }, (_, at) => suggestion(`fig ${at}`)),
  );
  await expect.poll(list).not.toBeNull();
  await pause(300);
  expect(sheet()!.getBoundingClientRect().bottom).toBeLessThanOrEqual(348);
  await userEvent.keyboard("{ArrowUp}");
  await expect
    .poll(() => address().getAttribute("aria-activedescendant"))
    .toBe("address-suggestions-option-13");
  await pause(100);
  const row = document.getElementById("address-suggestions-option-13")!.getBoundingClientRect();
  expect(row.bottom).toBeLessThanOrEqual(sheet()!.getBoundingClientRect().bottom);
});
