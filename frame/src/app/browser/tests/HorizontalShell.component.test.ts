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
  activate: vi.fn(async (_id: string) => ({ accepted: true, operation_id: null })),
  setLayout: vi.fn(async () => undefined),
  panelOverlay: vi.fn(
    async (
      _open: boolean,
      _x: number | null,
      _y: number | null,
      _width: number | null,
      _height: number | null,
    ) => undefined,
  ),
  setHidden: vi.fn(async () => undefined),
  peek: vi.fn(async () => undefined),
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
    panelOverlaySet: native.panelOverlay,
    historyCall: (async (_profile: string, call: { kind: string }) =>
      call.kind === "page"
        ? { kind: "page", visits: [], next: null }
        : call.kind === "closed_tabs"
          ? { kind: "closed", tabs: [] }
          : { kind: "removed", count: 0 }) as never,
    profilesGet: async () => ({ status: "error", data: null }) as never,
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

/** Opens History from the band's wide menu: the tool is what brings the
 *  card out in the horizontal layout now. */
async function openHistoryCard(screen: Awaited<ReturnType<typeof horizontalShell>>) {
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await screen.getByRole("menuitem", { name: /History/ }).click();
}

test("the stored horizontal choice bands the tabs over the address row", async () => {
  const screen = await horizontalShell();
  const shell = screen.container.querySelector<HTMLElement>(".shell")!;
  expect(shell.dataset.tabLayout).toBe("top");
  expect(screen.container.querySelector("[data-top-chrome]")).not.toBeNull();
  expect(screen.container.querySelector(".tab-strip")).not.toBeNull();
  expect(screen.container.querySelector(".address-row")).not.toBeNull();
  expect(screen.container.querySelectorAll("[data-zephium-address]")).toHaveLength(1);
  // Native was told the band, at its measured height.
  expect(native.setLayout).toHaveBeenCalledWith(true, expect.any(Number), expect.any(Boolean));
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

test("a tool brings the card out, and Esc or an outside press puts it away", async () => {
  const screen = await horizontalShell();
  const aside = screen.container.querySelector<HTMLElement>(".browser-sidebar")!;
  const stage = screen.container.querySelector<HTMLElement>(".stage-column")!;
  const before = stage.getBoundingClientRect();
  // No button in the band opens a panel any more.
  expect(
    screen.container.querySelector('[data-top-chrome] button[aria-label="Browser sidebar"]'),
  ).toBeNull();
  await openHistoryCard(screen);
  await expect.poll(() => aside.hasAttribute("data-peek"), { timeout: 3000 }).toBe(true);
  expect(native.peek).toHaveBeenCalled();
  // Over the page, not beside it: the stage has not moved.
  const during = stage.getBoundingClientRect();
  expect(Math.abs(during.left - before.left)).toBeLessThan(1);
  expect(Math.abs(during.width - before.width)).toBeLessThan(1);

  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await expect.poll(() => aside.hasAttribute("data-peek"), { timeout: 3000 }).toBe(false);

  await openHistoryCard(screen);
  await expect.poll(() => aside.hasAttribute("data-peek"), { timeout: 3000 }).toBe(true);
  stage.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  await expect.poll(() => aside.hasAttribute("data-peek"), { timeout: 3000 }).toBe(false);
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
    false,
  );
});

test("picking the tool again puts the card away", async () => {
  const screen = await horizontalShell();
  const aside = screen.container.querySelector<HTMLElement>(".browser-sidebar")!;
  await openHistoryCard(screen);
  await expect.poll(() => aside.hasAttribute("data-peek"), { timeout: 3000 }).toBe(true);
  await openHistoryCard(screen);
  await expect.poll(() => aside.hasAttribute("data-peek"), { timeout: 3000 }).toBe(false);
});

test("Escape closes an open panel before the card under it", async () => {
  const screen = await horizontalShell();
  const aside = screen.container.querySelector<HTMLElement>(".browser-sidebar")!;
  await openHistoryCard(screen);
  await expect.poll(() => aside.hasAttribute("data-peek"), { timeout: 3000 }).toBe(true);

  const utilities = screen.container.querySelector<HTMLButtonElement>(".utilities-trigger")!;
  utilities.click();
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
  const [raised, px, py, pw, ph] = native.panelOverlay.mock.calls.at(-1)!;
  const rect = panel.getBoundingClientRect();
  expect(raised).toBe(true);
  expect(px).toBeCloseTo(rect.left, 0);
  expect(py).toBeCloseTo(rect.top, 0);
  expect(pw).toBeCloseTo(rect.width, 0);
  expect(ph).toBeCloseTo(rect.height, 0);
  expect(native.setLayout).toHaveBeenLastCalledWith(
    true,
    Math.round(band.getBoundingClientRect().bottom),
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
    .toBe(false);
  // The panel took the key; the card it was opened over is still out.
  expect(aside.hasAttribute("data-peek")).toBe(true);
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
