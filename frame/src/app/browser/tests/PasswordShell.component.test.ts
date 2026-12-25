import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { favicons } from "$domain/favicons";
import { pagePasswords } from "$domain/page-passwords";
import { preferences } from "$domain/preferences";
import { surface } from "$domain/surface";
import { tabs } from "$domain/tabs";
import * as sidebar from "$session/sidebar-mode.svelte";
import Shell from "../Shell.svelte";
import { paint } from "./look-bench";

const old = vi.hoisted(() => vi.fn());
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: async () => {},
    sidebarResize: async () => false,
    sidebarResizeGuide: async () => true,
    settingSet: async () => ({ accepted: true, operation_id: null }),
    settingGet: async () => null,
    keymapEntries: async () => [],
    tabLayoutSet: async () => {},
    surfaceRimSet: async () => {},
    panelOverlaySet: async () => {},
    oldPasswords: old,
    chromeModal: async () => {},
    pagePasswords: async (_tab, action) => ({
      status: "ok",
      data:
        action.kind === "find"
          ? {
              kind: "accounts",
              id: 1,
              origin: "https://github.example",
              accounts: [{ username: "person", note: null }],
            }
          : { kind: "done" },
    }),
  });
});

beforeEach(() => {
  old.mockReset().mockResolvedValue({ status: "ok", data: "none" });
});

afterEach(() => {
  sidebar.setMode("default");
  pagePasswords.dispose();
  favicons.dispose();
  surface.dispose();
  tabs.dispose();
  preferences.dispose();
});

test.each([1100, 680])("the front tab's logins open under the band at %ipx", async (width) => {
  await page.viewport(width, 640);
  const view = await render(Shell);
  await paint();
  await pagePasswords.init();
  const key = view.getByRole("button", { name: "Fill in a saved login", exact: true });
  emitNativeEvent("pagePasswordsChanged", { tab: "spotify", ready: true, offer: true });
  await expect.element(key).not.toBeInTheDocument();
  expect(view.container.querySelector(".password-card")).toBeNull();

  emitNativeEvent("pagePasswordsChanged", { tab: "github", ready: true, offer: false });
  await expect.element(key).toBeVisible();
  await key.click();
  const card = view.getByRole("dialog", { name: "Fill in a saved login" });
  await expect.element(card.getByText("person", { exact: true })).toBeVisible();
  await expect.element(key).toHaveAttribute("aria-expanded", "true");
  // The card settles into place.
  await expect
    .poll(() => card.element().getBoundingClientRect().top)
    .toBeGreaterThanOrEqual(key.element().getBoundingClientRect().bottom);
  const box = card.element().getBoundingClientRect();
  expect(box.left).toBeGreaterThanOrEqual(0);
  expect(box.right).toBeLessThanOrEqual(width);
  await page.screenshot({ path: `../../../../../target/look/passwords/shell-${width}.png` });
  await key.click();
  await expect.element(card).not.toBeInTheDocument();
});

test("a pressed field gets the site's logins only in the tab in front", async () => {
  await page.viewport(1100, 640);
  const view = await render(Shell);
  await paint();
  await pagePasswords.init();
  const change = {
    kind: "pressed",
    field: { x: 420, y: 200, width: 360, height: 46 },
    page: { x: 300, y: 56, width: 790, height: 574 },
    fresh: false,
  } as const;
  const hung = view.getByRole("dialog", { name: "Fill in a saved login" });
  emitNativeEvent("pagePasswordField", { tab: "spotify", change });
  await new Promise((resolve) => setTimeout(resolve, 300));
  await expect.element(hung).not.toBeInTheDocument();
  emitNativeEvent("pagePasswordField", { tab: "github", change });
  await expect.element(hung.getByText("person", { exact: true })).toBeVisible();
  await expect
    .poll(() => {
      const box = hung.element().getBoundingClientRect();
      return [box.left, box.top, box.width].map(Math.round);
    })
    .toEqual([420, 254, 360]);
  await page.screenshot({ path: "../../../../../target/look/passwords/shell-field.png" });
  // The key's card and the field's window never stand together.
  emitNativeEvent("pagePasswordsChanged", { tab: "github", ready: true, offer: false });
  await view.getByRole("button", { name: "Fill in a saved login", exact: true }).click();
  await expect
    .element(view.getByRole("dialog").getByRole("button", { name: "Close" }))
    .toBeVisible();
  expect(view.container.querySelectorAll("[role=dialog]").length).toBe(1);
  expect(pagePasswords.field("github")).toBeNull();
});

test("the front profile is asked about its old passwords once, and a new one never", async () => {
  await page.viewport(1100, 640);
  const closed = await render(Shell);
  await paint("incognito");
  await new Promise((resolve) => setTimeout(resolve, 200));
  expect(old).not.toHaveBeenCalled();
  await closed.unmount();
  tabs.dispose();
  const quiet = await render(Shell);
  await paint("default");
  await expect.poll(() => old.mock.calls).toEqual([["p", false]]);
  await expect.element(quiet.getByRole("dialog")).not.toBeInTheDocument();
  await quiet.unmount();
  tabs.dispose();

  old.mockReset().mockResolvedValueOnce({ status: "ok", data: "ask" });
  old.mockResolvedValue({ status: "ok", data: "kept" });
  const view = await render(Shell);
  await paint("default");
  const question = view.getByRole("dialog", { name: "Passwords saved before" });
  await expect.element(question).toBeVisible();
  await page.screenshot({ path: "../../../../../target/look/passwords/shell-question.png" });
  await question.getByRole("button", { name: "Later" }).click();
  await expect.element(question).not.toBeInTheDocument();
  expect(old.mock.calls.map(([, asked]) => asked)).toEqual([false, true]);
  await view.unmount();
});

test("the question about old passwords goes with the profile it was about", async () => {
  await page.viewport(1100, 640);
  old.mockResolvedValue({ status: "ok", data: "ask" });
  const view = await render(Shell);
  await paint("default");
  const question = view.getByRole("dialog", { name: "Passwords saved before" });
  await expect.element(question).toBeVisible();
  await paint("incognito");
  await expect.element(question).not.toBeInTheDocument();
  expect(old.mock.calls).toEqual([["p", false]]);
});
