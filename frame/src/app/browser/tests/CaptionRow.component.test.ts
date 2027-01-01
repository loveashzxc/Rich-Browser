import { flushSync } from "svelte";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { applyLanguage } from "$shared/lib/locale.svelte";
import * as tabLayout from "$session/tab-layout.svelte";
import { favicons } from "$domain/favicons";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import Shell from "../Shell.svelte";
import { settle, shot } from "./look-bench";

// The row the window's own three buttons stand in. Native draws them over the
// top right corner, centred on the row the frame measures for it.
const CAPTION = 138;

const native = vi.hoisted(() => ({
  settings: {} as Record<string, string>,
  layout: vi.fn(
    async (
      _horizontal: boolean,
      _height: number | null,
      _centre: number | null,
      _animate: boolean,
    ) => undefined,
  ),
}));
vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    surfaceRimSet: async () => {},
    panelOverlaySet: async () => {},
    tabLayoutSet: native.layout,
    tabsBootstrap: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async (key: string, value: string) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
  });
});

afterEach(async () => {
  tabLayout.dispose();
  favicons.dispose();
  surface.dispose();
  tabs.dispose();
  preferences.dispose();
  delete document.documentElement.dataset.density;
  await applyLanguage("en");
});

let projection = 500;
async function shell(layout: string, kind: "default" | "incognito" = "default") {
  native.settings = { "ui.tab-layout": layout };
  await surface.init();
  await tabs.init();
  await preferences.init();
  const tab = tabFixture({ id: "a", title: "Example", url: "https://example.com/" });
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++projection),
    profile: { id: "me", name: "Owner", kind },
    spaces: [],
    active_space_id: null,
    nodes: [{ id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } }],
    tabs: [tab],
    active: "a",
    split_group: null,
  });
  const screen = await render(Shell);
  tabLayout.adopt();
  await tabLayout.init();
  flushSync();
  return screen.container;
}

const middle = (element: Element) => {
  const box = element.getBoundingClientRect();
  return {
    x: box.left + box.width / 2,
    y: box.top + box.height / 2,
    left: box.left,
    right: box.right,
  };
};
const named = (container: Element, name: string) =>
  container.querySelector(`[data-top-chrome] button[aria-label="${name}"]`)!;

const UNIT = { compact: 28, comfortable: 32, roomy: 37 };
const CENTRE = {
  vertical: { compact: 19, comfortable: 23, roomy: 28.5 },
  horizontal: { compact: 20, comfortable: 22, roomy: 24.5 },
};

for (const layout of ["vertical", "horizontal"] as const) {
  test(`the corner is one line in every density, tabs ${layout}`, async () => {
    await page.viewport(1366, 768);
    const container = await shell(layout);
    for (const density of ["compact", "comfortable", "roomy"] as const) {
      document.documentElement.dataset.density = density;
      for (const width of [1024, 1366, 2560]) {
        await page.viewport(width, 768);
        const centre = CENTRE[layout][density];
        await expect.poll(() => native.layout.mock.calls.at(-1)?.[2]).toBe(centre);

        const list = middle(named(container, "Open tabs"));
        const profile = middle(container.querySelector("[data-top-chrome] .shelf .case")!);
        const bookmarks = middle(named(container, "Bookmarks"));
        const downloads = middle(named(container, "Downloads"));
        const row = layout === "vertical" ? [bookmarks, downloads, list] : [list];
        const address = middle(container.querySelector(".address-row form")!);
        for (const entry of layout === "vertical" ? [...row, profile, address] : [...row, profile])
          expect(Math.abs(entry.y - centre)).toBeLessThanOrEqual(0.5);
        expect(Math.abs(bookmarks.y - address.y)).toBeLessThanOrEqual(0.5);
        expect(downloads.y).toBe(bookmarks.y);

        // One step from each to the next, the profile's circle included.
        const step = UNIT[density] + 4;
        [...row, profile].reduce((before, entry) => {
          expect(entry.x - before.x).toBeCloseTo(step, 3);
          return entry;
        });
        expect(downloads.x - bookmarks.x).toBeCloseTo(step, 3);

        // The profile stands the same way off the window's buttons in both
        // layouts, and neither it nor its picture reaches under them.
        expect(width - profile.right).toBeCloseTo(CAPTION + 6, 3);
        for (const child of container.querySelectorAll("[data-top-chrome] .shelf .case *"))
          expect(child.getBoundingClientRect().right).toBeLessThanOrEqual(profile.right + 0.01);

        // The room to drag the window by lies between the address and the
        // icons, never within them.
        const grip = container.querySelector(
          layout === "vertical" ? ".window-grip" : ".strip-space",
        )!;
        const room = grip.getBoundingClientRect();
        expect(room.width).toBeGreaterThanOrEqual(64);
        expect(room.right).toBeLessThanOrEqual((layout === "vertical" ? bookmarks : list).left);
        if (layout === "vertical") expect(room.left).toBeGreaterThanOrEqual(address.right);
        expect(document.elementFromPoint(room.left + 32, centre)).toBe(grip);
      }
      await page.viewport(1366, 768);
      await settle();
      await shot(`caption-row-${layout}-${density}`);
    }
  });

  test(`the corner keeps its line in Work and in Russian, tabs ${layout}`, async () => {
    await page.viewport(1366, 768);
    const container = await shell(layout);
    const before = middle(container.querySelector("[data-top-chrome] .shelf .case")!);
    await applyLanguage("ru");
    flushSync();
    const translated = middle(container.querySelector("[data-top-chrome] .shelf .case")!);
    expect([translated.x, translated.y]).toEqual([before.x, before.y]);
    emitNativeEvent("uiCommand", "browser.work");
    await expect.poll(() => surface.currentPage()).toBe("work");
    await settle();
    const work = middle(container.querySelector("[data-top-chrome] .shelf .case")!);
    expect([work.x, work.y]).toEqual([before.x, before.y]);
    expect(native.layout.mock.calls.at(-1)?.[2]).toBe(CENTRE[layout].comfortable);
  });

  test(`a private window's last icon keeps off the window's buttons, tabs ${layout}`, async () => {
    await page.viewport(1366, 768);
    const container = await shell(layout, "incognito");
    expect(container.querySelector("[data-top-chrome] .shelf")).toBeNull();
    const list = middle(named(container, "Open tabs"));
    expect(Math.abs(list.y - CENTRE[layout].comfortable)).toBeLessThanOrEqual(0.5);
    expect(1366 - list.right).toBeGreaterThanOrEqual(CAPTION);
  });
}

test("a switch of layout gives native the other row's centre", async () => {
  await page.viewport(1366, 768);
  await shell("vertical");
  await expect.poll(() => native.layout.mock.calls.at(-1)?.[2]).toBe(23);
  await preferences.set("ui.tab-layout", "horizontal");
  flushSync();
  tabLayout.adopt();
  await expect.poll(() => native.layout.mock.calls.at(-1)?.[2]).toBe(22);
  expect(native.layout.mock.calls.at(-1)?.[0]).toBe(true);
});

test("the drag room gives way only when the row cannot hold it", async () => {
  await page.viewport(1366, 768);
  const container = await shell("vertical");
  const grip = container.querySelector(".window-grip")!;
  const width = () => grip.getBoundingClientRect().width;
  await expect.poll(width).toBe(64);
  await page.viewport(670, 600);
  await expect.poll(width).toBeLessThan(64);
  const room = grip.getBoundingClientRect();
  expect(room.width).toBeGreaterThanOrEqual(24);
  expect(document.elementFromPoint(room.left + 12, room.top + room.height / 2)).toBe(grip);
});

for (const layout of ["vertical", "horizontal"] as const) {
  test(`a private window says so for as long as it is open, tabs ${layout}`, async () => {
    await applyLanguage("ru");
    await page.viewport(1366, 768);
    const container = await shell(layout, "incognito");
    const label = page.getByText("Приватное окно", { exact: true });
    await expect.element(label).toBeVisible();
    const plate = container.querySelector<HTMLElement>(".private-window")!;
    const list = named(container, "Открытые вкладки");
    expect(plate.closest("button")).toBeNull();
    expect(plate.hasAttribute("data-tauri-drag-region")).toBe(true);
    expect(plate.offsetHeight).toBe(28);
    expect(Math.abs(plate.offsetWidth - 152)).toBeLessThanOrEqual(6);
    expect(plate.getBoundingClientRect().right).toBeLessThanOrEqual(
      list.getBoundingClientRect().left,
    );
    expect(Math.abs(middle(plate).y - middle(list).y)).toBeLessThanOrEqual(0.5);
    for (const theme of ["dark", "light"] as const) {
      document.documentElement.dataset.theme = theme;
      await settle();
      await shot(`private-${layout}-${theme}`);
    }

    await page.viewport(700, 600);
    expect(plate.offsetWidth).toBe(32);
    expect(plate.textContent).toContain("Приватное окно");
    expect(middle(list).right).toBeLessThanOrEqual(700 - CAPTION);
  });
}

test("an ordinary window carries no private label", async () => {
  const container = await shell("horizontal");
  await settle();
  expect(container.querySelector(".private-window")).toBeNull();
});
