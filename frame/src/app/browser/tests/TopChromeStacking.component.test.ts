import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { flushSync } from "svelte";
import type { SidebarNodeView, TabView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { preferences } from "$domain/preferences";
import { webext } from "$domain/webext";
import * as tabLayout from "$session/tab-layout.svelte";
import Shell from "../Shell.svelte";

// Regression: the band (.top-chrome) is an isolated stacking context for the
// Folio wash. Every dropdown inside it — the profile menu, the site tray,
// the page-request card — used to lose hit-testing to the New Tab page,
// which follows the band in the DOM and isolates its own ground. The menu
// stayed visible but dead: elementFromPoint named the page, and a real
// click never reached the item. The band now carries a z-index above the
// stage; these tests mount the real shell over a real New Tab and click
// through, in both themes and both tab layouts.

const native = vi.hoisted(() => ({
  layout: "horizontal" as "horizontal" | "vertical",
  activate: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  setLayout: vi.fn(async () => undefined),
  panelOverlay: vi.fn(
    async (
      _cut: string,
      _x: number | null,
      _y: number | null,
      _width: number | null,
      _height: number | null,
    ) => undefined,
  ),
  setHidden: vi.fn(async () => undefined),
  peek: vi.fn(async () => undefined),
  setPinned: vi.fn(async () => ({ status: "ok" as const, data: null })),
  setBlocking: vi.fn(async (_enabled: boolean) => ({ accepted: true, operation_id: null })),
  answerPageRequest: vi.fn(async () => ({ accepted: true, operation_id: null })),
  runCommand: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: native.activate,
    tabsAnswerPageRequest: native.answerPageRequest,
    runCommand: native.runCommand,
    sidebarSetWidth: async () => {},
    sidebarSetHidden: native.setHidden,
    sidebarPeek: native.peek,
    tabLayoutSet: native.setLayout,
    surfaceRimSet: async () => {},
    panelOverlaySet: native.panelOverlay,
    historyCall: (async (_profile: string, call: { kind: string }) =>
      call.kind === "page"
        ? { kind: "page", visits: [], next: null }
        : call.kind === "closed_tabs"
          ? { kind: "closed", tabs: [] }
          : { kind: "removed", count: 0 }) as never,
    downloadCall: (async () => ({
      kind: "page",
      entries: [],
      next: null,
      supported: true,
      cleanup: { running: false, error: null },
    })) as never,
    profilesGet: async () => ({ status: "error", data: null }) as never,
    webExtensionList: async () =>
      ({
        status: "ok",
        data: [
          {
            profile_id: "p1",
            install_id: "i1",
            id: "e1",
            name: "Dark Reader",
            version: "4.9.0",
            description: "",
            enabled: true,
            icon: null,
            state: "running",
            error: null,
            warnings: [],
            limitations: [],
            access: "all",
            sites: [],
            site_scoped: false,
            has_options: false,
            held_update: null,
            sideloaded: false,
            pinned: false,
          },
        ],
      }) as never,
    webExtensionSetPinned: native.setPinned,
    blockerStatus: async () =>
      ({
        status: "ok",
        data: {
          projection_revision: "1".padStart(32, "0"),
          protection: "active",
          applied_enabled: true,
          desired_enabled: true,
          can_enable: true,
          preference: "authoritative",
          site: null,
        },
      }) as never,
    blockerSetEnabled: native.setBlocking,
    searchShortcutDefaults: async () => [],
    settingGet: async (key: string) => (key === "ui.tab-layout" ? native.layout : null),
    settingSet: async () => ({ accepted: true, operation_id: "0000000000000001" }),
  });
});

afterEach(() => {
  surface.dispose();
  tabs.dispose();
  tabLayout.dispose();
  preferences.dispose();
  document.documentElement.dataset.theme = "";
  vi.clearAllMocks();
});

/** Each snapshot is newer than any an earlier test left behind. */
let stamp = 7;

async function shellOverNewTab(tabOverrides: Partial<TabView> = {}) {
  await page.viewport(1100, 700);
  await surface.init();
  await tabs.init();
  await preferences.init();
  // The active tab has no URL yet: the shell paints the real New Tab page
  // in the stage, the surface that used to swallow the band's menus.
  const active = tabFixture({ id: "a", title: "New Tab", url: "", ...tabOverrides });
  const other = tabFixture({ id: "b", title: "Tab b", url: "https://example.com/" });
  const all = [active, other];
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++stamp),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes,
    tabs: all,
    active: "a",
    split_group: null,
  });
  const screen = await render(Shell);
  tabLayout.adopt();
  await tabLayout.init();
  flushSync();
  await expect
    .poll(() => screen.container.querySelector(".newtab"), { timeout: 5000 })
    .not.toBeNull();
  // The New Tab search field takes focus when it lands; wait for it so its
  // arrival cannot steal focus from a menu opened right after mount.
  await expect
    .poll(() => screen.container.querySelector(".newtab input"), { timeout: 5000 })
    .not.toBeNull();
  return screen;
}

/** Every element matching `selector` under `root` must be the hit target at
 *  its own centre — not covered by the page beneath the band. */
function expectHitTargets(root: HTMLElement, selector: string) {
  const items = [...root.querySelectorAll<HTMLElement>(selector)];
  expect(items.length).toBeGreaterThan(0);
  for (const item of items) {
    const rect = item.getBoundingClientRect();
    const hit = document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2);
    expect(
      hit === item || item.contains(hit),
      `${selector} "${item.textContent?.trim().slice(0, 24)}" centre hit ${hit?.tagName}.${hit?.className ?? ""} instead; rect=${rect.left},${rect.top},${rect.width}x${rect.height} viewport=${window.innerWidth}x${window.innerHeight}`,
    ).toBe(true);
  }
  return items;
}

/** Poll the hit targets until the opening motion settles. */
async function pollHitTargets(root: () => HTMLElement | null, selector: string) {
  await expect
    .poll(
      () => {
        const el = root();
        if (!el) return false;
        try {
          expectHitTargets(el, selector);
          return true;
        } catch {
          return false;
        }
      },
      { timeout: 5000 },
    )
    .toBe(true);
}

const folioPanel = (screen: Awaited<ReturnType<typeof shellOverNewTab>>) =>
  screen.container.querySelector<HTMLElement>(".folio-panel");

/** Open the band's profile menu with a real (hit-checked) click and wait
 *  until its stack reports open. */
async function openBandMenu(screen: Awaited<ReturnType<typeof shellOverNewTab>>) {
  const trigger = screen.container.querySelector<HTMLElement>(
    '[data-top-chrome] button[aria-label^="Tools"]',
  )!;
  await page.elementLocator(trigger).click();
  const stack = () => screen.container.querySelector<HTMLElement>("[data-top-chrome] .shelf-stack");
  await expect.poll(() => stack()?.dataset.open, { timeout: 5000 }).toBe("true");
  return stack;
}

test("Escape from the profile menu restores focus to its band trigger", async () => {
  native.layout = "horizontal";
  const screen = await shellOverNewTab();
  const stack = await openBandMenu(screen);
  const item = screen.getByRole("menuitem", { name: /History/ }).element() as HTMLElement;
  item.focus();
  item.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await expect.poll(() => stack()?.dataset.open).not.toBe("true");
  expect(document.activeElement).toBe(
    screen.container.querySelector('[data-top-chrome] button[aria-label^="Tools"]'),
  );
});

test("horizontal, light: the profile menu stands over the New Tab and its items act", async () => {
  native.layout = "horizontal";
  document.documentElement.dataset.theme = "light";
  const screen = await shellOverNewTab();
  const stack = await openBandMenu(screen);
  await pollHitTargets(stack, '[role="menuitem"]');

  // Real clicks (hit-target checked) must reach the handlers.
  await screen.getByRole("menuitem", { name: /History/ }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 5000 }).toBe("history");

  await openBandMenu(screen);
  await expect.poll(() => folioPanel(screen), { timeout: 5000 }).toBeNull();
  await screen.getByRole("menuitem", { name: /Downloads/ }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 5000 }).toBe("downloads");

  await openBandMenu(screen);
  await expect.poll(() => folioPanel(screen), { timeout: 5000 }).toBeNull();
  await screen.getByRole("menuitem", { name: "Settings", exact: true }).click();
  // The wide menu's Settings row is a native command; the native side
  // answers with the settings page (simulated here, as the shell tests do).
  expect(native.runCommand).toHaveBeenCalledWith("browser.settings");
  emitNativeEvent("uiCommand", "browser.settings");
  await expect
    .poll(() => screen.container.querySelector(".settings-stage-nav"), { timeout: 5000 })
    .not.toBeNull();
});

test("horizontal, dark: the profile menu's extensions row acts over the New Tab", async () => {
  native.layout = "horizontal";
  document.documentElement.dataset.theme = "dark";
  const screen = await shellOverNewTab();
  const stack = await openBandMenu(screen);
  await pollHitTargets(stack, '[role="menuitem"]');
  await screen.getByRole("menuitem", { name: /Extensions/ }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 5000 }).toBe("extensions");
  await screen.getByRole("button", { name: "Pin Dark Reader" }).click();
  expect(native.setPinned).toHaveBeenCalledWith("e1", true);
});

test("vertical, light and dark: the band profile menu stands inside the window over the New Tab", async () => {
  native.layout = "vertical";
  document.documentElement.dataset.theme = "light";
  const screen = await shellOverNewTab();
  // Tabs at the side still keep the profile in the top band, and its menu is
  // the same wide one as with tabs on top: inside the window, every row
  // reachable. The sidebar's dock holds no second profile button.
  const triggers = screen.container.querySelectorAll('button[aria-label^="Tools"]');
  expect(triggers).toHaveLength(1);
  expect(screen.container.querySelector(".browser-sidebar button[aria-label^='Tools']")).toBeNull();
  const stack = await openBandMenu(screen);
  await pollHitTargets(stack, "[role='menuitem']");
  const rect = stack()!.getBoundingClientRect();
  expect(rect.top).toBeGreaterThanOrEqual(0);
  expect(rect.bottom).toBeLessThanOrEqual(window.innerHeight);
  expect(rect.left).toBeGreaterThanOrEqual(0);
  expect(rect.right).toBeLessThanOrEqual(window.innerWidth);
  await screen.getByRole("menuitem", { name: /History/ }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 5000 }).toBe("history");

  // Same menu in the dark theme.
  document.documentElement.dataset.theme = "dark";
  const dark = await openBandMenu(screen);
  await pollHitTargets(dark, "[role='menuitem']");
  const darkRect = dark()!.getBoundingClientRect();
  expect(darkRect.top).toBeGreaterThanOrEqual(0);
  expect(darkRect.bottom).toBeLessThanOrEqual(window.innerHeight);
});

for (const layout of ["vertical", "horizontal"] as const) {
  test(`${layout}: the resting address text stands on its field's centre at any width`, async () => {
    native.layout = layout;
    const screen = await shellOverNewTab();
    const centred = async (told: string) => {
      for (const width of [1024, 1366, 2560]) {
        await page.viewport(width, 800);
        const input = screen.container.querySelector<HTMLInputElement>("[data-zephium-address]")!;
        const field = input.closest<HTMLElement>(".address-field")!;
        await expect
          .poll(
            () => {
              const box = input.getBoundingClientRect();
              const style = getComputedStyle(input);
              const left = box.left + parseFloat(style.paddingLeft);
              const right = box.right - parseFloat(style.paddingRight);
              const around = field.getBoundingClientRect();
              return Math.abs((left + right) / 2 - (around.left + around.right) / 2);
            },
            { timeout: 3000, message: `${told}, ${width}` },
          )
          .toBeLessThanOrEqual(1);
      }
    };
    await centred("new tab");
    const show = (change: Partial<TabView>) =>
      emitNativeEvent("tabChanged", { ...tabs.activeTab()!, ...change });
    show({ projection_revision: revision(++stamp), url: `https://${"long.".repeat(30)}example/` });
    await centred("a long address");
    show({
      projection_revision: revision(++stamp),
      capture: { camera: "active", microphone: "none", navigation_id: "0000000000000001" },
    });
    await expect
      .poll(() => screen.container.querySelector(".address-field .find-glyph"))
      .toBeNull();
    await centred("a camera in use");
  });
}

test("horizontal, dark: the site tray inside the band acts over the New Tab", async () => {
  native.layout = "horizontal";
  document.documentElement.dataset.theme = "dark";
  const screen = await shellOverNewTab();
  const trigger = screen.container.querySelector<HTMLElement>(".utilities-trigger")!;
  await page.elementLocator(trigger).click();
  const panel = () =>
    screen.container.querySelector<HTMLElement>(".utilities-panel[data-open='true']");
  await expect.poll(panel, { timeout: 5000 }).not.toBeNull();
  await expect
    .poll(() => panel()!.querySelector('[role="switch"]'), { timeout: 5000 })
    .not.toBeNull();
  await pollHitTargets(panel, ".utilities-panel button");
  await screen.getByRole("switch", { name: "Block ads and trackers" }).click();
  await expect.poll(() => native.setBlocking.mock.calls.length).toBe(1);
  // The panel was raised over the page as a native cut, at its own rect.
  await expect
    .poll(() => native.panelOverlay.mock.calls.some(([cut]) => cut !== "closed"), { timeout: 5000 })
    .toBe(true);
});

test("a download permission card under the field is clickable over the New Tab", async () => {
  native.layout = "horizontal";
  document.documentElement.dataset.theme = "light";
  const screen = await shellOverNewTab();
  emitNativeEvent("tabChanged", {
    ...tabs.activeTab()!,
    projection_revision: revision(42),
    page_request: {
      kind: "download",
      request: 9,
      site: "discord.com",
      filename: "DiscordSetup.exe",
      allowed: false,
      unclicked: false,
    },
    page_request_serial: 3,
  });
  const card = () => screen.container.querySelector<HTMLElement>("[data-zephium-page-request]");
  await expect.poll(card, { timeout: 5000 }).not.toBeNull();
  await pollHitTargets(card, "button");
  await screen.getByRole("button", { name: "Allow", exact: true }).click();
  expect(native.answerPageRequest).toHaveBeenCalledWith("a", 3, "allow");
  // And the card was raised over the native page at its rect.
  await expect
    .poll(() => native.panelOverlay.mock.calls.some(([cut]) => cut !== "closed"), { timeout: 5000 })
    .toBe(true);
});

test("horizontal, dark: the extensions button inside the band acts over the New Tab", async () => {
  native.layout = "horizontal";
  document.documentElement.dataset.theme = "dark";
  const screen = await shellOverNewTab();
  await webext.refresh();
  await screen.getByRole("button", { name: "Extensions", exact: true }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 5000 }).toBe("extensions");
  await screen.getByRole("button", { name: "Manage extensions" }).click();
  // Opening a browser page is a native command; the native side answers
  // with the page (simulated here, as the shell tests do).
  expect(native.runCommand).toHaveBeenCalledWith("browser.extensions");
  emitNativeEvent("uiCommand", "browser.extensions");
  await expect
    .poll(() => screen.container.querySelector('[data-page="extensions"]'), { timeout: 5000 })
    .not.toBeNull();
  // The panel was raised over the page as a native cut, at its own rect.
  expect(native.panelOverlay.mock.calls.some(([cut]) => cut !== "closed")).toBe(true);
});
