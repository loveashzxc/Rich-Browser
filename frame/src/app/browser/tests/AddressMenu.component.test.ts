import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { tabs } from "$domain/tabs";
import { AddressField } from "$features/address";
import { loadMenus } from "$features/menus";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";

const native = vi.hoisted(() => ({ clipboard: vi.fn(), navigate: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    clipboardText: native.clipboard,
    tabsNavigate: native.navigate,
    tabsBootstrap: async () => {},
    searchShortcutDefaults: async () => [],
    settingGet: async () => null,
    surfaceRimSet: async () => {},
    menuOverlaySet: async () => {},
    panelOverlaySet: async () => {},
    chromeMenuHost: async () => {},
    chromeMenuAnswer: async () => {},
    pageMenuHost: async () => {},
  });
});

const ADDRESS = "https://www.wikipedia.org/wiki/Premium";
const menu = () => page.getByRole("menu", { name: "Menu" });
const row = (name: string) => page.getByRole("menuitem", { name, exact: true });
const address = () => document.querySelector<HTMLInputElement>("[data-zephium-address]")!;
const settled = () => new Promise((done) => setTimeout(done, 60));
let clock = Date.now();
const stamp = () => revision((clock += 1));

beforeEach(async () => {
  vi.clearAllMocks();
  native.navigate.mockResolvedValue({ accepted: false, operation_id: null });
  await page.viewport(900, 600);
  await tabs.init();
  const tab = tabFixture({ projection_revision: stamp(), url: ADDRESS });
  emitNativeEvent("itemsChanged", {
    projection_revision: stamp(),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
  await render(AddressField);
  await render((await loadMenus()).default, { onsearchsettings: () => {} });
});
afterEach(() => tabs.dispose());

async function openMenu() {
  await userEvent.click(address(), { button: "right" });
  await expect.element(menu()).toBeInTheDocument();
  await expect.poll(() => menu().element().contains(document.activeElement)).toBe(true);
  await settled();
}

async function choose(name: string) {
  await row(name).click();
  await expect.element(menu()).not.toBeInTheDocument();
}

test("a right click edits the address, and its menu loses none of it", async () => {
  await openMenu();
  const input = address();
  expect(input.value).toBe(ADDRESS);
  await userEvent.keyboard("{Escape}");
  await expect.element(menu()).not.toBeInTheDocument();
  expect(document.activeElement).toBe(input);
  expect([input.selectionStart, input.selectionEnd]).toEqual([0, ADDRESS.length]);
  expect(native.navigate).not.toHaveBeenCalled();
});

test("a draft outlives the menu, and a paste into it can be undone", async () => {
  const input = address();
  input.focus();
  await userEvent.keyboard("half typed ");
  await openMenu();
  expect(input.value).toBe("half typed ");
  native.clipboard.mockResolvedValue("words");
  await choose("Paste");
  await expect.poll(() => input.value).toBe("half typed words");
  await userEvent.keyboard("{Control>}z{/Control}");
  expect(input.value).toBe("half typed ");
  expect(native.navigate).not.toHaveBeenCalled();
});

test("paste and go is typing the address and pressing Enter", async () => {
  native.clipboard.mockResolvedValue(" example.com/a ");
  await openMenu();
  expect(native.clipboard).not.toHaveBeenCalled();
  await choose("Paste and Go");
  await expect.poll(() => native.navigate.mock.calls).toEqual([["tab-1", " example.com/a "]]);
  // A refused address stays to be mended, marked as Enter would leave it.
  await expect.poll(() => address().getAttribute("aria-invalid")).toBe("true");
  expect(address().value).toBe(" example.com/a ");
});

test("the page taking the keyboard ends the edit along with the menu", async () => {
  await openMenu();
  const focus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
  window.dispatchEvent(new FocusEvent("blur"));
  await expect.element(menu()).not.toBeInTheDocument();
  focus.mockRestore();
  expect(address().value).toBe("www.wikipedia.org");
});
