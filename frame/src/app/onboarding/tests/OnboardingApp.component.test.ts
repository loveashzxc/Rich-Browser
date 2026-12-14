import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { Material } from "$shared/ipc/bindings";
import { browserImport, type ImportAdapter, type ImportJob } from "$domain/browser-import";
import { fakeTabs } from "./onboarding-tabs.svelte";
import OnboardingApp from "../OnboardingApp.svelte";

const native = vi.hoisted(() => ({
  settings: {} as Record<string, string>,
  intro: 0,
  ready: 0,
  finished: 0,
  discoveryCalls: 0,
  opens: true,
  material: "none" as Material,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async (key: string, value: string) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
    uiInfo: async () => ({ material: native.material }),
    operationsReconcile: async () => [],
    operationAcknowledge: async () => true,
    uiReady: async () => {
      native.ready++;
      return true;
    },
    onboardingFinish: async () => {
      native.finished++;
      return native.opens;
    },
    workLocalServers: async () => {
      native.discoveryCalls++;
      return [];
    },
    defaultBrowserStatus: async () => ({ can_request: false, is_default: false }),
    onboardingPlayIntro: async () => {
      native.intro++;
      return true;
    },
    keymapEntries: async () => [
      {
        id: "url.focus",
        title: "Open Location",
        group: "view",
        accelerator: "CmdOrCtrl+L",
        default_accelerator: "CmdOrCtrl+L",
        customizable: true,
        customized: false,
      },
    ],
    launcherTrigger: async () => ({
      shortcut: "CmdOrCtrl+Shift+Space",
      default_shortcut: "CmdOrCtrl+Shift+Space",
      registered: true,
      editable: true,
      double_tap: "off",
      double_tap_supported: true,
      accessibility: true,
    }),
  });
});
vi.mock("$domain/tabs", async () => ({
  tabs: (await import("./onboarding-tabs.svelte")).fakeTabs,
}));

let report: ((job: ImportJob) => void) | null = null;
const importer: ImportAdapter = {
  sources: async () => [
    {
      id: "arc",
      browser: "arc",
      name: "Arc",
      profiles: [{ id: "Default", name: "Personal" }],
      kinds: ["bookmarks", "history"],
      needsPermission: false,
      running: false,
    },
    {
      id: "chrome",
      browser: "chrome",
      name: "Chrome",
      profiles: [{ id: "Default", name: "Alex" }],
      kinds: ["bookmarks", "history"],
      needsPermission: false,
      running: false,
    },
    {
      id: "safari",
      browser: "safari",
      name: "Safari",
      profiles: [],
      kinds: ["bookmarks", "history"],
      needsPermission: true,
      running: false,
    },
  ],
  start: async () => true,
  cancel: async () => {},
  onProgress: (listener) => {
    report = listener;
    return () => (report = null);
  },
  openPermissionSettings: async () => {},
};

beforeEach(async () => {
  report = null;
  native.settings = {};
  native.intro = 0;
  native.ready = 0;
  native.finished = 0;
  native.discoveryCalls = 0;
  native.opens = true;
  native.material = "none";
  fakeTabs.reset();
  browserImport.provide(importer);
  await page.viewport(1320, 860);
});
afterEach(() => {
  browserImport.provide(null);
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.material;
  document.body.style.background = "";
});

const start = () => page.getByRole("button", { name: "Start browsing" });

test("first run opens without an intro or provider setup and preserves a saved layout", async () => {
  native.settings["ui.tab-layout"] = "vertical";
  fakeTabs.showPage("https://example.com/");
  render(OnboardingApp);
  await expect.poll(() => native.ready).toBe(1);
  await expect
    .element(page.getByRole("heading", { name: "Welcome to Rich Browser" }))
    .toBeVisible();
  expect(native.settings["ui.tab-layout"]).toBe("vertical");
  expect(native.intro).toBe(0);
  expect(native.discoveryCalls).toBe(0);
  expect(report).toBeNull();
  await page.getByRole("button", { name: "Skip setup" }).click();
  await expect.poll(() => native.finished).toBe(1);
  expect(fakeTabs.opened()).toBe(1);
});

test("a refused handover leaves the settings available for retry", async () => {
  native.opens = false;
  render(OnboardingApp);
  await start().click();
  await expect.element(page.getByRole("alert")).toBeVisible();
  expect(native.settings["ui.tab-layout"]).toBe("horizontal");
  native.opens = true;
  await start().click();
  await expect.poll(() => native.finished).toBe(2);
  await expect.poll(() => document.querySelector(".onboarding")).toBeNull();
});

test("import is opt-in and blocks handover until the native job finishes", async () => {
  render(OnboardingApp);
  await page.getByRole("button", { name: "Import", exact: true }).click();
  await page.getByRole("radio", { name: "Arc" }).click();
  await page.getByRole("button", { name: "Import", exact: true }).click();
  report?.({
    source: "arc",
    profile: "Default",
    finished: false,
    cancelled: false,
    kinds: [
      { kind: "bookmarks", state: "done", done: 1204, total: 1204 },
      { kind: "history", state: "running", done: 9200, total: 18392 },
    ],
  });
  await expect.element(start()).toBeDisabled();
  report?.({
    source: "arc",
    profile: "Default",
    finished: true,
    cancelled: false,
    kinds: [
      { kind: "bookmarks", state: "done", done: 1204, total: 1204 },
      { kind: "history", state: "done", done: 18392, total: 18392 },
    ],
  });
  await expect.element(page.getByText("19,596 items brought over")).toBeVisible();
  await page.getByRole("button", { name: "Back" }).click();
  await expect.element(start()).toBeEnabled();
  expect(native.finished).toBe(0);
});
