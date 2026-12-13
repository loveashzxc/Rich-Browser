import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type { AccountV1, LoginItemStatus } from "$shared/ipc/bindings";
import { accountFixture } from "$shared/testing/account";
import * as settings from "../lib/settings-state.svelte";
import type { SettingsSection } from "../lib/settings-model";
import SettingsLookStage from "./SettingsLookStage.svelte";

const native = vi.hoisted(() => ({
  account: null as AccountV1 | null,
  login: { supported: true, enabled: false, needs_approval: false } as LoginItemStatus,
}));
// A look bench, not a contract test: commands the pages read in passing
// answer nothing, and the ones the shot depends on answer for real.
vi.mock("$shared/ipc/bindings", async () => {
  const known: Record<string, (...args: never[]) => Promise<unknown>> = {
    accountGet: async () => ({ account: native.account!, fault: null, retry_after: null }),
    loginItemStatus: async () => native.login,
    defaultBrowserStatus: async () => ({ is_default: false, can_request: true }),
    aboutInfo: async () => ({ version: "1.0.5", os: "Windows", arch: "x86_64" }),
    updateStatus: async () => ({ state: "upToDate" }),
    settingGet: async () => null,
    keymapEntries: async () => [],
  };
  return {
    commands: new Proxy(known, {
      get: (target, key) =>
        typeof key === "string" ? (target[key] ?? (async () => null)) : undefined,
    }),
  };
});

import Editor from "../components/appearance/AppearanceEditor.svelte";
import { preferences } from "$domain/preferences";
import { folio } from "$domain/appearance";
import { tick } from "svelte";
vi.mock("$domain/preferences", async (original) => {
  const actual = await original<typeof import("$domain/preferences")>();
  const { PreferenceFixture } = await import("$shared/testing/preferences.svelte");
  const p = new PreferenceFixture();
  p.value = (key) =>
    p.values[key] ?? actual.preferences.value(key as import("$domain/preferences").PreferenceKey);
  p.values = {
    "ui.density": "comfortable",
    "ui.address-layout": "wide",
    "ui.material": "auto",
    appearance: "light",
    "ui.folio-colors": "",
  };
  return { preferences: Object.assign(p, { workEnabled: () => true }) };
});
const output = import.meta.env.VITE_RICH_SHOTS;
async function shot(name: string) {
  if (!output) return;
  await new Promise((resolve) => setTimeout(resolve, 300));
  await page.screenshot({ path: output + "/" + name + ".png" });
}
test("Folio presets, arbitrary HEX and independent point editing", async () => {
  const result = await render(Editor, { onclose: () => {} });
  const panel = document.querySelector<HTMLElement>(".studio-panel")!;
  panel.style.cssText =
    "position:fixed;right:125px;top:89px;width:390px;background:var(--color-menu);border-radius:18px;box-shadow:0 12px 40px #0003";
  await page.viewport(1366, 768);
  for (const [name, count] of [
    ["Lagoon", 1],
    ["Dusk", 3],
    ["Jade", 3],
    ["Iris", 3],
    ["Neutral", 0],
    ["Rose", 1],
  ] as const) {
    await page.getByRole("button", { name, exact: true }).click();
    await tick();
    expect(document.querySelectorAll(".dot")).toHaveLength(count);
  }
  for (const w of [1366, 2560]) {
    await page.viewport(w, w === 1366 ? 768 : 1440);
    for (const theme of ["light", "dark"]) {
      document.documentElement.dataset.theme = theme;
      await shot(w + "-" + theme + "-editor");
    }
  }
  document.querySelector<HTMLButtonElement>(".dot")!.click();
  const hex = page.getByRole("textbox", { name: "HEX" });
  await hex.fill("#19ce84");
  await shot("2560-dark-picker");
  await page.getByRole("button", { name: "Close tool", exact: true }).last().click();
  await tick();
  expect(preferences.value("ui.folio-colors")).toContain("#19ce84");
  const dot = document.querySelector<HTMLButtonElement>(".dot")!;
  dot.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
  await tick();
  expect(dot.style.left).toBe("15%");
  await page.getByRole("button", { name: "Add color" }).click();
  await hex.fill("#933bce");
  await page.getByRole("button", { name: "Close tool", exact: true }).last().click();
  await shot("2560-dark-custom");
  await page.getByRole("button", { name: "Remove selected color" }).click();
  await tick();
  expect(document.querySelectorAll(".dot")).toHaveLength(1);
  await page.getByRole("button", { name: "Spacious" }).click();
  await expect.poll(() => preferences.value("ui.density")).toBe("roomy");
  await page
    .getByRole("group", { name: "Address bar" })
    .getByRole("button", { name: "Compact" })
    .click();
  await expect.poll(() => preferences.value("ui.address-layout")).toBe("float");
  await result.unmount();
  folio.preview(null);
}, 30000);
test.runIf(output)(
  "Settings sections at both Folio reference sizes",
  async () => {
    await preferences.set("ui.density", "comfortable");
    await preferences.set("ui.address-layout", "wide");
    await preferences.set("ui.folio-colors", "");
    native.account = accountFixture();
    const screen = await render(SettingsLookStage);
    for (const width of [2560, 1366]) {
      await page.viewport(width, width === 2560 ? 1440 : 768);
      for (const id of [
        "appearance",
        "tabs",
        "performance",
        "privacy",
        "extensions",
        "newtab",
        "language",
        "about",
      ] as SettingsSection[]) {
        settings.select(id);
        for (const theme of ["light", "dark"]) {
          document.documentElement.dataset.theme = theme;
          await shot(width + "-" + theme + "-" + id);
        }
      }
    }
    await screen.unmount();
  },
  90000,
);
