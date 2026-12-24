import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import "$styles/global.css";
import AddressFieldHost from "./AddressFieldHost.svelte";

const store = vi.hoisted(() => ({
  installed: null as { id: string; name: string } | null,
  failure: null as string | null,
  prepare: vi.fn(async (_tab: string) => {}),
  uninstall: vi.fn(async (_id: string) => {}),
  dismissError: vi.fn(),
  modal: vi.fn(async (_open: boolean) => {}),
}));

vi.mock("$domain/webext", () => ({
  webext: {
    isAvailable: () => true,
    named: () => store.installed,
    isInstalling: () => false,
    isRemovalAsked: () => false,
    settleRemovalAsk: () => {},
    review: () => null,
    error: () => store.failure,
    prepare: store.prepare,
    uninstall: store.uninstall,
    dismissError: store.dismissError,
  },
}));
vi.mock("$domain/surface", async (original) => ({
  ...(await original<typeof import("$domain/surface")>()),
  surface: { currentPage: () => null },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabsBootstrap: async () => {},
    panelOverlaySet: async () => {},
    chromeModal: store.modal,
    searchShortcutDefaults: async () => [],
    settingGet: async () => null,
  });
});

const listing = `https://chromewebstore.google.com/detail/fixture/${"a".repeat(32)}`;
let clock = Date.now();
const stamp = () => revision((clock += 1));

afterEach(() => {
  tabs.dispose();
  store.installed = null;
  store.failure = null;
  vi.clearAllMocks();
});

async function field(url: string) {
  await tabs.init();
  const tab = tabFixture({ projection_revision: stamp(), url });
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
  await render(AddressFieldHost, { compact: false, bottomGap: false });
  const box = () => document.querySelector(".address-field")!.getBoundingClientRect();
  const form = () => document.querySelector("form")!.getBoundingClientRect();
  return { tab, box, form };
}

// The row of the band is one line high and the page lies under it, so whatever
// hangs below the field is hidden.
async function inTheRow(name: string, view: Awaited<ReturnType<typeof field>>) {
  const button = page.getByRole("button", { name });
  await expect.element(button).toBeVisible();
  const rect = button.element().getBoundingClientRect();
  const box = view.box();
  expect(rect.top).toBeGreaterThanOrEqual(box.top);
  expect(rect.bottom).toBeLessThanOrEqual(box.bottom);
  expect(rect.right).toBeLessThanOrEqual(box.right);
  expect(view.form().height).toBe(box.height);
  return button;
}

for (const width of [670, 1366]) {
  test(`the store button stands inside the address row at ${width}px`, async () => {
    await page.viewport(width, 700);
    const view = await field(listing);
    await (await inTheRow("Add to Rich Browser", view)).click();
    expect(store.prepare).toHaveBeenCalledExactlyOnceWith(view.tab.id);
  });
}

test("removal is asked in a dialog over the page", async () => {
  store.installed = { id: "a".repeat(32), name: "Fixture" };
  const view = await field(listing);
  await (await inTheRow("Remove from Rich Browser", view)).click();
  await expect.element(page.getByText("Remove Fixture and its data?")).toBeVisible();
  await expect.poll(() => store.modal.mock.lastCall?.[0]).toBe(true);
  expect(view.form().height).toBe(view.box().height);
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  expect(store.uninstall).toHaveBeenCalledExactlyOnceWith("a".repeat(32));
  await expect.poll(() => store.modal.mock.lastCall?.[0]).toBe(false);
});

test("a failure is shown in a dialog over the page and can be closed", async () => {
  store.failure = "No connection.";
  await field(listing);
  await expect.element(page.getByRole("alert")).toHaveTextContent("No connection.");
  await expect.poll(() => store.modal.mock.lastCall?.[0]).toBe(true);
  await page.getByRole("button", { name: "Close", exact: true }).click();
  expect(store.dismissError).toHaveBeenCalledOnce();
});
