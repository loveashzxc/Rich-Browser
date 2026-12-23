import { describe, expect, it, vi } from "vitest";
import { searchSections } from "../lib/settings-model";

describe("settings discovery", () => {
  it("finds nested preferences by their localized vocabulary", () => {
    expect(searchSections("interface language").map((section) => section.id)).toContain("general");
    expect(searchSections("motion").map((section) => section.id)).toContain("appearance");
    expect(searchSections("download").map((section) => section.id)).toContain("general");
  });
  it("matches every search word and distinguishes no results", () => {
    expect(searchSections("  WINDOW tint  ").map((section) => section.id)).toEqual(["appearance"]);
    expect(searchSections("accent downloads")).toEqual([]);
    expect(searchSections("unfindablephrase")).toEqual([]);
  });
});

it("finds the agent destinations without exposing unimplemented controls", async () => {
  const { searchSettings, searchSections, sections } = await import("../lib/settings-model");
  expect(sections.some((section) => String(section.id) === "plugins")).toBe(false);
  expect(searchSections("models").some((section) => section.id === "ai")).toBe(true);
  expect(searchSections("site access").some((section) => section.id === "sites")).toBe(true);
  expect(searchSections("MCP").some((section) => section.id === "mcp")).toBe(true);
  for (const query of ["API key", "Jev", "TypeSafe"]) {
    expect(searchSettings(query).map(({ section, target }) => ({ section, target }))).toEqual([
      { section: "ai", target: "work.decisions.key" },
    ]);
  }
  expect(searchSettings("Decisions").some((result) => result.section === "work")).toBe(false);
  expect(searchSettings("reset settings").some((result) => result.target === "about.reset")).toBe(
    true,
  );
});

it("no longer offers an Account section, in sections or search", async () => {
  const { sections, searchSettings } = await import("../lib/settings-model");
  expect(sections.some((section) => String(section.id) === "account")).toBe(false);
  expect(searchSettings("account").some((result) => String(result.section) === "account")).toBe(
    false,
  );
});

it("stands every page in exactly one of the eight categories", async () => {
  const { categories, sections } = await import("../lib/settings-model");
  expect(categories).toHaveLength(8);
  const stood = categories.flatMap(({ id, parts, pages }) => [id, ...parts, ...pages]);
  expect(stood.toSorted()).toEqual(sections.map((section) => section.id).toSorted());
});

it("opens every earlier deep link where its settings now stand", async () => {
  const state = await import("../lib/settings-state.svelte");
  const { categoryOf } = await import("../lib/settings-model");
  const home = {
    language: "general",
    general: "general",
    profiles: "general",
    appearance: "appearance",
    newtab: "appearance",
    tabs: "tabs",
    search: "tabs",
    privacy: "privacy",
    passwords: "passwords",
    work: "work",
    ai: "work",
    skills: "work",
    memory: "work",
    sites: "work",
    mcp: "work",
    features: "features",
    focus: "features",
    extensions: "features",
    performance: "performance",
    shortcuts: "performance",
    about: "performance",
  };
  for (const [id, category] of Object.entries(home)) {
    state.handleNativeSection(`settings.section.${id}`);
    expect(categoryOf(state.section()).id, id).toBe(category);
  }
  state.handleNativeSection("settings.section.language");
  expect(state.highlighted()).toBe("languages.interface");
  state.handleNativeSection("settings.section.search");
  expect(state.highlighted()).toBe("search.provider");
});

it("offers the passwords in a release, in navigation and search", async () => {
  vi.resetModules();
  vi.stubEnv("DEV", false);
  try {
    const model = await import("../lib/settings-model");
    expect(model.sections.map(({ id }) => id)).toContain("passwords");
    expect(model.searchSections("passwords").map(({ id }) => id)).toContain("passwords");
    expect(model.searchSettings("passwords").map(({ section }) => section)).toContain("passwords");
  } finally {
    vi.unstubAllEnvs();
    vi.resetModules();
  }
});

it("finds every real tab option", async () => {
  const { searchSettings } = await import("../lib/settings-model");
  for (const [query, target] of [
    ["tab layout", "tabs.layout"],
    ["archive", "tabs.archive"],
    ["site folders", "tabs.auto-folders"],
    ["other apps", "tabs.external"],
    ["close buttons", "tabs.close-button"],
    ["login", "general.login"],
  ]) {
    expect(searchSettings(query!).some((result) => result.target === target)).toBe(true);
  }
});

it("finds the page zoom options", async () => {
  const { searchSettings } = await import("../lib/settings-model");
  for (const [query, target] of [
    ["default zoom", "appearance.zoom"],
    ["zoom levels", "appearance.zoom-levels"],
  ]) {
    expect(searchSettings(query!).some((result) => result.target === target)).toBe(true);
  }
});

it("takes each feature's pages out of navigation and search while its switch is off", async () => {
  const off = new Set<string>();
  vi.resetModules();
  vi.doMock("$domain/preferences", async (actual) => {
    const real = (await actual()) as typeof import("$domain/preferences");
    return {
      preferences: {
        ...real.preferences,
        workEnabled: () => !off.has("work"),
        enabled: (feature: string) => !off.has(feature),
      },
    };
  });
  const { shownSections, searchSettings, searchSections } = await import("../lib/settings-model");
  const shown = () => shownSections().map((section) => section.id);
  expect(shown()).toEqual(expect.arrayContaining(["work", "ai", "focus", "features"]));
  off.add("work");
  const gone = new Set(["ai", "skills", "memory", "sites", "mcp", "work"]);
  expect(shown().filter((id) => gone.has(id))).toEqual([]);
  for (const query of ["models", "skills", "memory", "site access", "MCP", "API key", "dictation"])
    expect(searchSettings(query).some((result) => gone.has(result.section))).toBe(false);
  expect(searchSections("models").some((section) => gone.has(section.id))).toBe(false);
  off.add("time");
  expect(shown()).not.toContain("focus");
  expect(searchSettings("AI").map((result) => result.target)).not.toContain("ai.enabled");
  vi.doUnmock("$domain/preferences");
});

it("offers SmartScreen search results only on Windows", async () => {
  for (const windows of [false, true]) {
    vi.resetModules();
    vi.doMock("$shared/platform", () => ({ IS_WINDOWS: windows, IS_MAC: !windows }));
    const model = await import("../lib/settings-model");
    expect(
      model.searchSettings("SmartScreen").some((field) => field.target === "privacy.smartscreen"),
    ).toBe(windows);
    expect(model.searchSections("SmartScreen").some((section) => section.id === "privacy")).toBe(
      windows,
    );
  }
  vi.doUnmock("$shared/platform");
});

it.each([
  ["profile", "Rich Browser needs to restart to keep browsing safely in a profile."],
  [
    "runtime_update",
    "A newer WebView2 is installed. Rich Browser starts using it after a restart.",
  ],
] as const)("About localizes the restart reason (%s)", async (reason, message) => {
  vi.resetModules();
  vi.doMock("$domain/runtime", () => ({
    runtime: {
      status: () => ({
        restart_required: true,
        restart_reason: reason,
        session_set_aside: false,
        user_content_degraded_scope_count: 0,
        security_advisories: [],
      }),
      pendingRelaunch: () => false,
      relaunch: async () => false,
    },
  }));
  vi.doMock("$domain/updates", () => ({
    systemUpdateTarget: () => null,
  }));
  try {
    const { render } = await import("svelte/server");
    const { default: AboutPage } = await import("../components/sections/AboutPage.svelte");
    const html = render(AboutPage).body;
    expect(html).toContain("Restart needed");
    expect(html).toContain(message);
  } finally {
    vi.doUnmock("$domain/runtime");
    vi.doUnmock("$domain/updates");
    vi.resetModules();
  }
});

// The retired updater's "updates.auto-check" setting was removed from the
// catalog with the updater; there is no install-timing text left to check.
