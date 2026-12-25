import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import * as tools from "$session/tools.svelte";
import Shell from "../Shell.svelte";

vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    tabLayoutSet: async () => {},
    surfaceRimSet: async () => {},
    panelOverlaySet: async () => {},
  });
});

afterEach(() => {
  tools.close();
  surface.dispose();
  tabs.dispose();
  document.documentElement.removeAttribute("data-material");
});

test("acrylic retains its color wash through the transparent material reset", () => {
  const root = document.documentElement;
  root.setAttribute("data-material", "acrylic");
  const acrylic = getComputedStyle(document.body).backgroundColor;
  expect(acrylic).not.toBe("rgba(0, 0, 0, 0)");
  expect(acrylic).toMatch(/(?:0\.28|28%)/);
  root.setAttribute("data-theme", "dark");
  expect(getComputedStyle(document.body).backgroundColor).toMatch(/(?:0\.52|52%)/);
  root.removeAttribute("data-theme");
  root.setAttribute("data-material", "mica");
  expect(getComputedStyle(document.body).backgroundColor).toMatch(/(?:0\.2\b|20%)/);
  root.setAttribute("data-material", "vibrancy");
  expect(getComputedStyle(document.body).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  root.setAttribute("data-material", "none");
  expect(getComputedStyle(document.body).backgroundColor).not.toBe("rgba(0, 0, 0, 0)");
});

test("a tool floats over the vertical shell without reserving a page title band", async () => {
  await surface.init();
  await tabs.init();
  tools.open("downloads");
  const screen = await render(Shell);
  expect(screen.container.querySelector("[data-zephium-address]")).not.toBeNull();
  // The downloads panel hangs over the page; the stage keeps its own top.
  await expect
    .poll(() => screen.container.querySelector(".folio-panel")?.getAttribute("data-panel"))
    .toBe("downloads");
  expect(screen.container.querySelector(".title-band")).toBeNull();
  const stage = screen.container.querySelector(".stage-column")!;
  const band = screen.container.querySelector<HTMLElement>("[data-top-chrome]")!;
  expect(
    Math.abs(stage.getBoundingClientRect().top - (band.getBoundingClientRect().bottom + 6)),
  ).toBeLessThan(2);
});
