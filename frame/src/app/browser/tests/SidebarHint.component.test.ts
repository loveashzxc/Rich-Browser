import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { applyLanguage } from "$shared/lib/locale.svelte";
import Shell from "../Shell.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabLayoutSet: async () => {},
    sidebarSetHidden: async () => {},
  });
});

afterEach(async () => {
  delete document.documentElement.dataset.theme;
  await applyLanguage("en");
  surface.dispose();
  tabs.dispose();
});

async function emptySidebar() {
  await page.viewport(900, 640);
  await surface.init();
  await tabs.init();
  const tab = tabFixture();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(50),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [tab],
    active: tab.id,
    split_group: null,
  });
  const screen = await render(Shell);
  await expect.poll(() => screen.container.querySelector(".dock-sites-hint")).not.toBeNull();
  return screen.container.querySelector<HTMLElement>(".dock-sites-hint")!;
}

/** WCAG contrast of the hint against every ground painted under it. */
function contrast(hint: HTMLElement) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true })!;
  const paint = (colour: string) => {
    context.fillStyle = colour;
    context.fillRect(0, 0, 1, 1);
  };
  const read = () => {
    const [r, g, b] = [...context.getImageData(0, 0, 1, 1).data].slice(0, 3).map((value) => {
      const c = value / 255;
      return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  };
  const grounds: string[] = [];
  for (let node: HTMLElement | null = hint; node; node = node.parentElement)
    grounds.unshift(getComputedStyle(node).backgroundColor);
  paint(document.documentElement.dataset.theme === "light" ? "#fff" : "#000");
  grounds.forEach(paint);
  const under = read();
  paint(getComputedStyle(hint).color);
  const over = read();
  return (Math.max(over, under) + 0.05) / (Math.min(over, under) + 0.05);
}

test.each(["dark", "light"])("the empty slot names Essentials and reads (%s)", async (theme) => {
  document.documentElement.dataset.theme = theme;
  const hint = await emptySidebar();
  expect(hint.textContent?.trim()).toBe("Drag a tab to “Essentials”");
  expect(hint.querySelector("svg")).not.toBeNull();
  expect(hint.closest("[data-essentials-drop]")).not.toBeNull();
  expect(contrast(hint)).toBeGreaterThanOrEqual(4.5);
});

test.each(["ru", "de", "uk"] as const)(
  "the hint stays inside its column (%s)",
  async (language) => {
    await applyLanguage(language);
    const hint = await emptySidebar();
    const slot = hint.closest<HTMLElement>(".dock-sites")!;
    // As narrow as a column is ever drawn.
    slot.style.width = "150px";
    const frame = slot.getBoundingClientRect();
    const box = hint.getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(frame.left - 0.5);
    expect(box.right).toBeLessThanOrEqual(frame.right + 0.5);
    expect(box.bottom).toBeLessThanOrEqual(frame.bottom + 0.5);
    expect(slot.scrollWidth).toBeLessThanOrEqual(slot.clientWidth);
  },
);
