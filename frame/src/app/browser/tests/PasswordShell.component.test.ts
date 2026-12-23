import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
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
    panelOverlaySet: async () => {},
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
