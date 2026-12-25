import { flushSync } from "svelte";
import type { SidebarNodeView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision } from "$shared/testing/fixtures";
import * as tabLayout from "$session/tab-layout.svelte";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { favicons } from "$domain/favicons";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { preferences } from "$domain/preferences";
import Shell from "../Shell.svelte";
import { paint, settle, shot, wallpaper } from "./look-bench";

let projection = 100;
const native = vi.hoisted(() => ({
  overlay: vi.fn(async () => undefined),
  settings: {} as Record<string, string>,
}));
vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    isMaximized: async () => false,
    onResized: async () => () => {},
    onFocusChanged: async () => () => {},
    minimize: async () => {},
    toggleMaximize: async () => {},
    close: async () => {},
  }),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    surfaceRimSet: async () => {},
    panelOverlaySet: native.overlay,
    tabLayoutSet: async () => {},
    tabsBootstrap: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async () => ({ accepted: true, operation_id: null }),
  });
});

afterEach(() => {
  tabLayout.dispose();
  favicons.dispose();
  surface.dispose();
  tabs.dispose();
  preferences.dispose();
  document.getElementById("wallpaper")?.remove();
});

// Windows acrylic without our layer is the system's own milky frost; Mica Alt
// is near-opaque, keeping only the wallpaper's hue. The window's colour is the
// body wash in material.css.
const BACKDROPS = {
  acrylic: { light: "rgb(250 250 250 / 45%)", dark: "rgb(44 44 44 / 45%)" },
  mica: { light: "rgb(238 238 240 / 86%)", dark: "rgb(30 30 34 / 86%)" },
};

for (const [material, glass] of Object.entries(BACKDROPS))
  for (const theme of ["dark", "light"] as const) {
    test(`windows over ${material}, ${theme}`, async () => {
      await page.viewport(1100, 760);
      native.settings = { appearance: theme };
      document.documentElement.dataset.theme = theme;
      document.documentElement.dataset.material = material;
      await paint();
      const screen = await render(Shell);
      wallpaper("violet", theme, theme === "light" ? "#ffffff" : "#0d1117", {
        glass: glass[theme],
        inset: "40px 8px 8px 256px",
      });
      await settle();
      await shot(material === "acrylic" ? `windows-${theme}` : `windows-${material}-${theme}`);
      // Windows draws its own caption buttons over the window's corner; the
      // chrome draws none of its own there.
      expect(screen.container.querySelector('[aria-label="Close"]')).toBeNull();
    });
  }

test.each(["light", "dark"])(
  "the %s download request stays centered after resize",
  async (theme) => {
    native.settings = { "ui.tab-layout": "horizontal", appearance: theme };
    document.documentElement.dataset.theme = theme;
    const screen = await gripShell(5);
    const tab = tabs.activeTab()!;
    emitNativeEvent("tabChanged", {
      ...tab,
      projection_revision: revision(++projection),
      page_request_serial: 1,
      page_request: {
        kind: "download",
        request: 1,
        site: "discord.com",
        filename: "DiscordSetup.exe",
        allowed: false,
        unclicked: false,
      },
    });
    const card = screen.getByRole("alertdialog");
    await expect.element(card).toHaveTextContent("DiscordSetup.exe");
    for (const [width, height] of [
      [2560, 1440],
      [1366, 768],
    ] as const) {
      await page.viewport(width, height);
      const box = card.element().getBoundingClientRect();
      const address = screen.container.querySelector(".address-row form")!.getBoundingClientRect();
      expect(box.left + box.width / 2).toBeCloseTo(address.left + address.width / 2);
      expect(box.width).toBe(364);
      expect(box.top).toBeCloseTo(address.bottom + 8);
      await expect
        .poll(() => native.overlay.mock.calls.at(-1))
        .toEqual([
          "see_through",
          Math.round(box.left),
          Math.round(box.top),
          364,
          Math.round(box.height),
          18,
        ]);
      const allow = card.getByRole("button", { name: "Allow" }).element();
      const rect = allow.getBoundingClientRect();
      expect(
        allow.contains(
          document.elementFromPoint(rect.left + rect.width / 2, rect.top + rect.height / 2),
        ),
      ).toBe(true);
    }
    await shot("download-request-" + theme);
  },
);

async function gripShell(count: number) {
  await page.viewport(1100, 700);
  await surface.init();
  await tabs.init();
  await preferences.init();
  const all = [
    ...Array.from({ length: count }, (_, i) => (i === 0 ? "a" : i === 1 ? "b" : `tab-${i}`)),
    "p1",
  ].map((id) => tabFixture({ id, title: `Tab ${id}`, url: "https://discord.com/" }));
  const nodes: SidebarNodeView[] = all.map((tab) => ({
    id: tab.id,
    parent_id: null,
    section: tab.id === "p1" ? "pinned" : "today",
    kind: { type: "tab", tab_id: tab.id },
  }));
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(++projection),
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

test.each(
  ["horizontal", "vertical"].flatMap((layout) =>
    [1, 5, 12, 30].map((count) => ({ layout, count })),
  ),
)(
  "the window grip stays clear in $layout with $count tabs and a pin",
  async ({ layout, count }) => {
    native.settings = { "ui.tab-layout": layout };
    const screen = await gripShell(count);
    const strip = screen.container.querySelector<HTMLElement>(".strip-tabs")!;
    if (layout === "horizontal") {
      expect(strip.hasAttribute("data-tauri-drag-region")).toBe(true);
      expect(strip.children.length).toBe(count);
    }
    for (const [width, height] of [
      [1366, 768],
      [2560, 1440],
    ] as const) {
      await page.viewport(width, height);
      for (const size of [28, 32, 37]) {
        screen.container
          .querySelector<HTMLElement>(".top-chrome")!
          .style.setProperty("--u", size + "px");
        const grip = screen.container.querySelector<HTMLElement>(".strip-space, .window-grip")!;
        const box = grip.getBoundingClientRect();
        expect(box.width).toBeGreaterThanOrEqual(64);
        expect(box.right).toBeLessThan(width - 129);
        expect(document.elementFromPoint(box.left + 32, box.top + box.height / 2)).toBe(grip);
      }
    }
  },
);
