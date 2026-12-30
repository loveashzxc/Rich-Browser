import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { flushSync } from "svelte";
import type { SidebarNodeView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { preferences } from "$domain/preferences";
import * as tabLayout from "$session/tab-layout.svelte";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({
  chromeMenu: vi.fn(async () => true),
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
}));

vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabsActivate: native.activate,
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
          {
            profile_id: "p1",
            install_id: "i2",
            id: "e2",
            name: "Bitwarden",
            version: "1.0.0",
            description: "",
            enabled: false,
            icon: null,
            state: "off",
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
    chromeMenuPopup: native.chromeMenu as never,
    searchShortcutDefaults: async () => [],
    settingGet: async (key: string) => (key === "ui.tab-layout" ? "horizontal" : null),
    settingSet: async () => ({ accepted: true, operation_id: "0000000000000001" }),
  });
});

afterEach(() => {
  surface.dispose();
  tabs.dispose();
  tabLayout.dispose();
  preferences.dispose();
  vi.clearAllMocks();
});

async function horizontalShell() {
  await page.viewport(1100, 700);
  await surface.init();
  await tabs.init();
  await preferences.init();
  const all = ["a", "b", "p1"].map((id) => tabFixture({ id, title: `Tab ${id}` }));
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id === "p1" ? "pinned" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(7),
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
  return screen;
}

/** Opens History from the band's wide menu: the tool floats over the page. */
async function openHistoryCard(screen: Awaited<ReturnType<typeof horizontalShell>>) {
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await screen.getByRole("menuitem", { name: /History/ }).click();
}

const folioPanel = (screen: Awaited<ReturnType<typeof horizontalShell>>) =>
  screen.container.querySelector<HTMLElement>(".folio-panel");

test("the stored horizontal choice bands the tabs over the address row", async () => {
  const screen = await horizontalShell();
  const shell = screen.container.querySelector<HTMLElement>(".shell")!;
  expect(shell.dataset.tabLayout).toBe("top");
  expect(screen.container.querySelector("[data-top-chrome]")).not.toBeNull();
  expect(screen.container.querySelector(".tab-strip")).not.toBeNull();
  expect(screen.container.querySelector(".address-row")).not.toBeNull();
  expect(screen.container.querySelectorAll("[data-zephium-address]")).toHaveLength(1);
  // Native was told the band, at its measured height.
  expect(native.setLayout).toHaveBeenCalledWith(
    true,
    expect.any(Number),
    expect.any(Number),
    expect.any(Boolean),
  );
  expect(native.setHidden).toHaveBeenCalledWith(true);
});

test("the sidebar starts away and off the row; the stage spans the window", async () => {
  const screen = await horizontalShell();
  const aside = screen.container.querySelector<HTMLElement>(".browser-sidebar")!;
  // Away from the first frame: no width, no header of its own to duplicate
  // the band's navigation.
  expect(aside.hasAttribute("data-hidden")).toBe(true);
  expect(aside.querySelector("header")).toBeNull();
  expect(getComputedStyle(aside).position).toBe("absolute");
  const stage = screen.container
    .querySelector<HTMLElement>(".stage-column")!
    .getBoundingClientRect();
  expect(stage.left).toBeLessThan(20);
  expect(stage.right).toBeGreaterThan(1080);
});

test("a tool floats at the top-right over the page, and Esc or an outside press puts it away", async () => {
  const screen = await horizontalShell();
  const aside = screen.container.querySelector<HTMLElement>(".browser-sidebar")!;
  const stage = screen.container.querySelector<HTMLElement>(".stage-column")!;
  const before = stage.getBoundingClientRect();
  await openHistoryCard(screen);
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("history");
  const panel = folioPanel(screen)!;
  const band = screen.container.querySelector<HTMLElement>("[data-top-chrome]")!;
  // The opening motion settles a few pixels after mount; measure once settled.
  await expect
    .poll(() =>
      Math.abs(panel.getBoundingClientRect().top - (band.getBoundingClientRect().bottom + 3)),
    )
    .toBeLessThan(3);
  await expect.poll(() => Math.round(panel.getBoundingClientRect().width)).toBe(364);
  const rect = panel.getBoundingClientRect();
  expect(window.innerWidth - rect.right).toBeGreaterThanOrEqual(9);
  expect(window.innerWidth - rect.right).toBeLessThanOrEqual(230);
  await page
    .elementLocator(panel)
    .screenshot({ path: "../../../../../target/look/stage4-history.png" });
  // The sidebar card stays away; native was told to cut the panel over the page.
  expect(aside.hasAttribute("data-peek")).toBe(false);
  await expect
    .poll(() => native.panelOverlay.mock.calls.some(([cut]) => cut !== "closed"), { timeout: 3000 })
    .toBe(true);
  // Over the page, not beside it: the stage has not moved.
  const during = stage.getBoundingClientRect();
  expect(Math.abs(during.left - before.left)).toBeLessThan(1);
  expect(Math.abs(during.width - before.width)).toBeLessThan(1);

  // First Escape leaves the history search field; the second puts the panel away.
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await expect.poll(() => folioPanel(screen), { timeout: 3000 }).toBeNull();

  await openHistoryCard(screen);
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("history");
  stage.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await expect.poll(() => folioPanel(screen), { timeout: 3000 }).toBeNull();
});

test("bookmarks stand at the window's edge, a short panel under its button", async () => {
  const screen = await horizontalShell();
  const open = async (label: string) => {
    const button = screen.getByRole("button", { name: label, exact: true }).element();
    (button as HTMLElement).click();
    await expect.poll(() => folioPanel(screen), { timeout: 3000 }).not.toBeNull();
    return button.getBoundingClientRect();
  };
  const right = () =>
    Math.round(window.innerWidth - folioPanel(screen)!.getBoundingClientRect().right);

  await open("Bookmarks");
  await expect.poll(right).toBe(9);
  // The second press closes with its motion; a third during it brings it back.
  const bookmarks = screen.getByRole("button", { name: "Bookmarks", exact: true }).element();
  (bookmarks as HTMLElement).click();
  await expect.poll(() => folioPanel(screen)?.classList.contains("leaving")).toBe(true);
  (bookmarks as HTMLElement).click();
  await new Promise((done) => setTimeout(done, 200));
  expect(folioPanel(screen)?.classList.contains("leaving")).toBe(false);
  (bookmarks as HTMLElement).click();
  await expect.poll(() => folioPanel(screen), { timeout: 3000 }).toBeNull();

  const button = await open("Downloads");
  await expect.poll(right).toBe(Math.round(Math.max(9, window.innerWidth - button.right)));
});

test("settings stands at its full size where it fits and keeps its margins where it does not", async () => {
  const screen = await horizontalShell();
  emitNativeEvent("uiCommand", "browser.settings");
  const sheet = () => screen.container.querySelector<HTMLElement>(".settings-stage")!;
  await expect.poll(sheet).not.toBeNull();
  const margins = () => {
    const [at, stage] = [sheet(), sheet().parentElement!].map((el) => el.getBoundingClientRect());
    return [at!.left - stage!.left, stage!.right - at!.right, at!.top - stage!.top];
  };
  for (const [width, height] of [
    [1440, 900],
    [2560, 1440],
  ] as const) {
    await page.viewport(width, height);
    await expect.poll(() => sheet().offsetWidth).toBe(1140);
    expect(sheet().offsetHeight).toBe(740);
  }
  for (const width of [820, 1000, 1170]) {
    await page.viewport(width, 640);
    await expect.poll(() => Math.min(...margins())).toBeGreaterThanOrEqual(13.5);
    const [left, right, top] = margins();
    expect(Math.min(left!, right!)).toBeGreaterThanOrEqual(15.5);
    expect(top).toBeLessThan(15);
  }
});

test("settings is a page in the stage, not a card over it", async () => {
  const screen = await horizontalShell();
  const aside = screen.container.querySelector<HTMLElement>(".browser-sidebar")!;
  emitNativeEvent("uiCommand", "browser.settings");
  await expect
    .poll(() => screen.container.querySelector(".internal-stage .settings-stage-nav"), {
      timeout: 3000,
    })
    .not.toBeNull();
  // The card stays away: the navigation stands in the page's own rail.
  expect(aside.hasAttribute("data-peek")).toBe(false);
  const internal = screen.container.querySelector<HTMLElement>(".internal-stage")!;
  // One surface: no stage gutter left of the navigation, and the content's
  // own start corners are square where they meet the rail.
  expect(getComputedStyle(internal).paddingInlineStart).toBe("0px");
  await expect
    .poll(() => screen.container.querySelector<HTMLElement>(".settings-shell"), {
      timeout: 3000,
    })
    .not.toBeNull();
  expect(
    getComputedStyle(screen.container.querySelector<HTMLElement>(".settings-shell")!)
      .borderStartStartRadius,
  ).toBe("0px");
  // The rail stands on the window's chrome ground, lighter than the page
  // colour the content is painted with — the vertical column's own ground.
  const rail = screen.container.querySelector<HTMLElement>(".settings-stage-nav")!;
  expect(getComputedStyle(rail).backgroundColor).toBe("rgb(36, 36, 40)");
  expect(
    getComputedStyle(screen.container.querySelector<HTMLElement>(".settings-shell")!)
      .backgroundColor,
  ).toBe("rgb(30, 30, 34)");
  internal.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await new Promise((resolve) => setTimeout(resolve, 300));
  expect(screen.container.querySelector(".internal-stage")).not.toBeNull();

  // A portalled menu stands at the body, outside the stage element: choosing
  // from it is still choosing in Settings, not a press away from the page.
  const menu = document.createElement("div");
  menu.className = "ui-menu";
  document.body.append(menu);
  menu.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await new Promise((resolve) => setTimeout(resolve, 300));
  menu.remove();
  expect(screen.container.querySelector(".internal-stage")).not.toBeNull();
});

test("the band is one tab row and one field row, with the stage a gap below", async () => {
  const screen = await horizontalShell();
  const band = screen.container.querySelector<HTMLElement>("[data-top-chrome]")!;
  const strip = screen.container.querySelector<HTMLElement>(".tab-strip")!;
  const address = screen.container.querySelector<HTMLElement>(".address-row")!;
  const stage = screen.container.querySelector<HTMLElement>(".stage-column")!;
  expect(strip.getBoundingClientRect().height).toBeCloseTo(36, 1);
  expect(address.getBoundingClientRect().top).toBeCloseTo(
    strip.getBoundingClientRect().bottom + 6,
    1,
  );
  expect(address.getBoundingClientRect().height).toBeCloseTo(34, 1);
  expect(stage.getBoundingClientRect().top).toBeCloseTo(band.getBoundingClientRect().bottom + 6, 1);
  expect(native.setLayout).toHaveBeenLastCalledWith(
    true,
    Math.round(band.getBoundingClientRect().bottom),
    expect.any(Number),
    false,
  );
});

test("the profile menu replaces the tool panel, one floating surface at a time", async () => {
  const screen = await horizontalShell();
  await openHistoryCard(screen);
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("history");
  // Opening the profile menu puts the tool panel away…
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await expect.poll(() => folioPanel(screen), { timeout: 3000 }).toBeNull();
  await page
    .elementLocator(screen.container.querySelector<HTMLElement>(".shelf-stack")!)
    .screenshot({ path: "../../../../../target/look/stage4-profile.png" });
  // …and picking the tool from it opens the tool alone again.
  await screen.getByRole("menuitem", { name: /History/ }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("history");
});

test("the strip's list button floats the open tabs, and choosing one activates it", async () => {
  const screen = await horizontalShell();
  await screen.getByRole("button", { name: "Open tabs", exact: true }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("openTabs");
  const row = () =>
    [...folioPanel(screen)!.querySelectorAll<HTMLButtonElement>(".folio-row")].find((button) =>
      button.textContent?.includes("Tab b"),
    );
  await expect.poll(() => row()?.textContent).toContain("Tab b");
  row()!.click();
  expect(native.activate).toHaveBeenCalledWith("b");
  await expect.poll(() => folioPanel(screen), { timeout: 3000 }).toBeNull();
});

test("the profile menu's extensions row floats the installs with their pins", async () => {
  const screen = await horizontalShell();
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await screen.getByRole("menuitem", { name: /Extensions/ }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("extensions");
  await expect
    .poll(() => folioPanel(screen)?.querySelectorAll("button[data-extension-install]").length)
    .toBe(1);
  // A switched-off extension is managed on its page, not offered here.
  await expect.element(screen.getByRole("button", { name: "Manage extensions" })).toBeVisible();
  const pin = screen.getByRole("button", { name: "Pin Dark Reader" });
  await expect.element(pin).toHaveAttribute("aria-pressed", "false");
  await pin.click();
  expect(native.setPinned).toHaveBeenCalledWith("e1", true);
  await page
    .elementLocator(folioPanel(screen)!)
    .screenshot({ path: "../../../../../target/look/stage4-extensions.png" });
});

test("the profile menu's performance row floats the modes, one of them current", async () => {
  const screen = await horizontalShell();
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await screen.getByRole("menuitem", { name: /Performance/ }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("performance");
  await expect
    .poll(() => folioPanel(screen)?.querySelectorAll('[role="menuitemradio"]').length)
    .toBe(5);
  const radios = folioPanel(screen)!.querySelectorAll('[role="menuitemradio"]');
  expect([...radios].filter((row) => row.getAttribute("aria-checked") === "true")).toHaveLength(1);
});

test("the profile panel's cross puts the stack away", async () => {
  const screen = await horizontalShell();
  await screen.getByRole("button", { name: /^Tools/ }).click();
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  await expect.poll(() => stack.inert).toBe(false);
  await screen.container.querySelector<HTMLButtonElement>(".shelf-close")!.click();
  await expect.poll(() => stack.inert).toBe(true);
});

test("Escape leaves a field typed in first, and only then puts the panel away", async () => {
  const screen = await horizontalShell();
  await openHistoryCard(screen);
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("history");
  await expect.element(screen.getByRole("searchbox")).toBeVisible();
  const field = folioPanel(screen)!.querySelector<HTMLInputElement>('input[type="search"]')!;
  field.focus();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  expect(document.activeElement).not.toBe(field);
  expect(folioPanel(screen)).not.toBeNull();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await expect.poll(() => folioPanel(screen), { timeout: 3000 }).toBeNull();
});

test("the site panel replaces the tool panel, and Escape closes it alone", async () => {
  const screen = await horizontalShell();
  await openHistoryCard(screen);
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 3000 }).toBe("history");

  const utilities = screen.container.querySelector<HTMLButtonElement>(".utilities-trigger")!;
  utilities.click();
  // One floating surface at a time: the tray takes the corner from History.
  await expect.poll(() => folioPanel(screen), { timeout: 3000 }).toBeNull();
  await expect
    .poll(() => screen.container.querySelector(".utilities-panel[data-open='true']"), {
      timeout: 3000,
    })
    .not.toBeNull();
  const panel = screen.container.querySelector<HTMLElement>(".utilities-panel[data-open='true']")!;
  // The panel is cut over the page at its own rect; the band's published
  // height — the page's rect in native — does not grow for it.
  const band = screen.container.querySelector<HTMLElement>("[data-top-chrome]")!;
  await expect
    .poll(() => native.panelOverlay.mock.calls.length, { timeout: 3000 })
    .toBeGreaterThan(0);
  // The cut is where the panel comes to rest, even if taken while it slid in.
  await Promise.all(panel.getAnimations().map((motion) => motion.finished));
  const rect = panel.getBoundingClientRect();
  await expect
    .poll(() => native.panelOverlay.mock.calls.at(-1)?.[4], { timeout: 3000 })
    .toBe(Math.round(rect.height));
  const [raised, px, py, pw, ph] = native.panelOverlay.mock.calls.at(-1)!;
  expect(raised).toBe("solid");
  expect(px).toBeCloseTo(rect.left, 0);
  expect(py).toBeCloseTo(rect.top, 0);
  expect(pw).toBeCloseTo(rect.width, 0);
  expect(ph).toBeCloseTo(rect.height, 0);
  expect(native.setLayout).toHaveBeenLastCalledWith(
    true,
    Math.round(band.getBoundingClientRect().bottom),
    expect.any(Number),
    expect.any(Boolean),
  );

  (document.activeElement ?? panel).dispatchEvent(
    new KeyboardEvent("keydown", { key: "Escape", bubbles: true }),
  );
  await expect
    .poll(() => screen.container.querySelector(".utilities-panel[data-open='true']"), {
      timeout: 3000,
    })
    .toBeNull();
  await expect
    .poll(() => native.panelOverlay.mock.calls.at(-1)?.[0], { timeout: 3000 })
    .toBe("closed");
  // The tray took the key; the tool panel it replaced stays away.
  expect(folioPanel(screen)).toBeNull();
});

test("the strip is the only carrier of tab rows; the card carries none", async () => {
  const screen = await horizontalShell();
  for (const id of ["a", "b", "p1"]) {
    const rows = screen.container.querySelectorAll(`[data-zephium-tab-id="${id}"]`);
    expect(rows).toHaveLength(1);
    expect(screen.container.querySelector(".tab-strip")!.contains(rows[0]!)).toBe(true);
  }
  expect(screen.container.querySelectorAll(".browser-sidebar [data-zephium-tab-id]")).toHaveLength(
    0,
  );
});

test("choosing a chip in the strip activates its tab", async () => {
  const screen = await horizontalShell();
  screen.container
    .querySelector<HTMLButtonElement>('.tab-strip [data-zephium-tab-id="b"] .tab-open')!
    .click();
  expect(native.activate).toHaveBeenCalledWith("b");
});

test("the empty room of the top band has a menu of its own", async () => {
  const screen = await horizontalShell();
  const press = (element: Element) => {
    const event = new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      button: 2,
      clientX: 700,
      clientY: 12,
    });
    element.dispatchEvent(event);
    return event.defaultPrevented;
  };
  expect(press(screen.container.querySelector(".strip-tabs")!)).toBe(true);
  expect(native.chromeMenu).toHaveBeenCalledExactlyOnceWith(700, 12, true, true);
  expect(press(screen.container.querySelector("[data-top-chrome]")!)).toBe(true);
  expect(native.chromeMenu).toHaveBeenCalledTimes(2);
  // What stands on a tab belongs to the tab, not to the room around it.
  press(screen.container.querySelector('[data-zephium-tab-id="b"]')!);
  expect(native.chromeMenu).toHaveBeenCalledTimes(2);
});

test("the studio opened from Settings stands beside it where both fit, and over it where not", async () => {
  const screen = await horizontalShell();
  await page.viewport(1440, 900);
  emitNativeEvent("uiCommand", "browser.settings");
  const sheet = () => screen.container.querySelector<HTMLElement>(".settings-stage");
  const opener = () =>
    [...(sheet()?.querySelectorAll<HTMLElement>(".studio .field button") ?? [])].find((button) =>
      button.textContent?.includes("Studio"),
    );
  await screen.getByRole("button", { name: "Appearance", exact: true }).click();
  await expect.poll(opener, { timeout: 5000 }).toBeTruthy();
  const boxes = () =>
    [sheet()!, folioPanel(screen)!, sheet()!.querySelector(".live")!].map((element) =>
      element.getBoundingClientRect(),
    );
  opener()!.click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 5000 }).toBe("appearance");
  await expect.poll(() => sheet()!.dataset.beside).toBe("true");
  const [settings, studio] = boxes();
  expect(settings!.right).toBeLessThanOrEqual(studio!.left - 8);
  expect(settings!.left).toBeGreaterThanOrEqual(16);
  expect(window.innerWidth - studio!.right).toBeCloseTo(16, 0);

  // The window narrows under both: the studio goes back over the page.
  await page.viewport(1100, 700);
  await expect.poll(() => sheet()!.dataset.beside).toBeUndefined();
  await expect.poll(() => sheet()!.offsetWidth).toBeGreaterThan(1000);
  await page.viewport(1440, 900);
  await expect.poll(() => sheet()!.dataset.beside).toBe("true");
  await expect.element(page.getByRole("group", { name: "Density" }).last()).toBeVisible();
  expect(folioPanel(screen)!.querySelector(".stacked")!.textContent).toMatch(/^Density/);

  // Put away, it gives Settings its place in the middle back.
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await expect.poll(() => folioPanel(screen), { timeout: 3000 }).toBeNull();
  await expect.poll(() => sheet()!.offsetWidth).toBe(1140);
});

test("the studio opened from the profile menu leaves Settings where it is", async () => {
  const screen = await horizontalShell();
  await page.viewport(1440, 900);
  emitNativeEvent("uiCommand", "browser.settings");
  const sheet = () => screen.container.querySelector<HTMLElement>(".settings-stage");
  await expect.poll(sheet).not.toBeNull();
  await screen
    .getByRole("button", { name: /^Tools/ })
    .first()
    .click();
  await screen.getByRole("menuitem", { name: "Appearance", exact: true }).click();
  await expect.poll(() => folioPanel(screen)?.dataset.panel, { timeout: 5000 }).toBe("appearance");
  await new Promise((done) => setTimeout(done, 120));
  expect(sheet()!.dataset.beside).toBeUndefined();
  expect(sheet()!.offsetWidth).toBe(1140);
});
