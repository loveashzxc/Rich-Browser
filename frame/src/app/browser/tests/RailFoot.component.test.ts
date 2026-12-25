import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { emitNativeEvent } from "$shared/testing/native-events";
import { favicons } from "$domain/favicons";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import { preferences } from "$domain/preferences";
import * as sidebar from "$session/sidebar-mode.svelte";
import Shell from "../Shell.svelte";
import { paint, settle } from "./look-bench";

const native = vi.hoisted(() => ({
  layout: vi.fn(
    async (
      _horizontal: boolean,
      _height: number | null,
      _centre: number | null,
      _animate: boolean,
    ) => {},
  ),
}));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  const id = "01J00000000000000000000001";
  return mockBindings({
    pagePermissionCardHost: async () => {},
    profilesGet: async () => ({
      status: "ok" as const,
      data: {
        current: id,
        private: false,
        profiles: [
          {
            id,
            name: "Ada Lovelace",
            kind: "default" as const,
            avatar: { style: "initials" as const, color: 1, symbol: 0, revision: 1 },
          },
        ],
      },
    }),
    tabsBootstrap: async () => {},
    tabLayoutSet: native.layout,
    sidebarSetHidden: async () => {},
    surfaceRimSet: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    settingSet: async () => ({ accepted: true, operation_id: null }),
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingGet: async () => null,
    keymapEntries: async () => [],
  });
});

afterEach(() => {
  sidebar.setMode("default");
  favicons.dispose();
  surface.dispose();
  tabs.dispose();
  preferences.dispose();
});

const box = (element: Element | null) => {
  const rect = element?.getBoundingClientRect();
  return rect && { x: rect.x, y: rect.y, w: rect.width, h: rect.height };
};

test("Work keeps the profile control in the top band and gives its rail no foot of its own", async () => {
  await page.viewport(900, 640);
  await paint();
  const screen = await render(Shell);
  // The rail a Mac now keeps for Work and the tools, set directly.
  sidebar.setMode("compact");
  await settle();
  const shoot = async (name: string) => {
    for (const theme of ["dark", "light"]) {
      document.documentElement.dataset.theme = theme;
      await settle();
      await page.screenshot({ path: `../../../../../target/work-polish/${name}-${theme}.png` });
    }
    document.documentElement.dataset.theme = "dark";
  };
  await shoot("foot-browse");
  const profile = () => screen.container.querySelector("[data-top-chrome] .shelf .case");
  const railTools = () => screen.container.querySelector(".dock .shelf");
  await expect.poll(profile).not.toBeNull();
  // One profile stack in the window: the rail has none of its own.
  expect(railTools()).toBeNull();
  const browse = box(profile());
  // The default column layout: native is told so, with the band's measured
  // foot, the middle of its one row and no travel.
  const band = screen.container.querySelector("[data-top-chrome]")!;
  await expect
    .poll(() => native.layout.mock.calls.at(-1))
    .toEqual([false, Math.round(band.getBoundingClientRect().bottom) || 56, 23, false]);
  emitNativeEvent("uiCommand", "browser.work");
  await expect.poll(() => screen.container.querySelector(".shell.pb-0")).not.toBeNull();
  // Work's rail carries no tools either, and the profile control has not moved.
  await settle();
  expect(railTools()).toBeNull();
  await shoot("foot-work");
  expect(screen.container.querySelector(".work-case")).toBeNull();
  expect(box(profile())).toEqual(browse);
});
