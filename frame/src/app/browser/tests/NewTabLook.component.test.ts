import { afterEach, expect, test, vi } from "vitest";
import { cdp, page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import { resourceTestServer } from "$shared/testing/resources/server";
import type { SearchResult, SearchShortcut } from "$shared/ipc/bindings";
import { preferences } from "$domain/preferences";
import { loadNewTab } from "$features/newtab";
import { loadNewTabSearch } from "$features/search";
import NewTabLook from "./NewTabLook.svelte";
import { themed } from "./look-bench";

/** A slice of the default shortcuts: the engines and a few sites. */
const SHORTCUTS: SearchShortcut[] = (
  [
    ["google", "Google", ["g", "google"], "https://www.google.com/"],
    ["duckduckgo", "DuckDuckGo", ["d", "ddg", "duckduckgo"], "https://duckduckgo.com/"],
    ["bing", "Bing", ["b", "bing"], "https://www.bing.com/"],
    ["brave", "Brave", ["br", "brave"], "https://search.brave.com/"],
    ["perplexity", "Perplexity", ["pplx", "perplexity"], "https://www.perplexity.ai/"],
    ["chatgpt", "ChatGPT", ["gpt", "chatgpt"], "https://chatgpt.com/"],
    ["claude", "Claude", ["cl", "claude"], "https://claude.ai/"],
    ["wikipedia", "Wikipedia", ["w", "wiki", "wikipedia"], "https://en.wikipedia.org/"],
    ["youtube", "YouTube", ["yt", "youtube"], "https://www.youtube.com/"],
    ["google-maps", "Google Maps", ["gm", "maps"], "https://maps.google.com/"],
    ["github", "GitHub", ["gh", "github"], "https://github.com/"],
    ["reddit", "Reddit", ["r", "reddit"], "https://www.reddit.com/"],
  ] as const
).map(([id, name, keywords, home]) => ({
  id,
  name,
  keywords: [...keywords],
  search_url: `${home}?q={searchTerms}`,
  home_url: home,
  domain: new URL(home).hostname,
  suggestions: null,
  enabled: true,
}));

const native = vi.hoisted(() => ({
  call: vi.fn(),
  search: vi.fn(async (_query: string, _context: unknown) => true),
  settings: {} as Record<string, string>,
  profile: "00000000000000000000000501",
}));

// The new tab is drawn here as on macOS; NewTabMaterial covers Windows' caption band.
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    resourceCall: native.call,
    searchShortcutDefaults: async () => SHORTCUTS,
    faviconProbe: async () => true,
    settingGet: async (key: string) => native.settings[key] ?? null,
    newtabSearchContext: async () => ({
      window_id: "window",
      profile_id: native.profile,
      space_id: "space",
      session_id: "newtab:tab:1",
      request_id: "",
    }),
    newtabSearch: native.search,
    newtabRun: async () => ({ accepted: true, operation_id: null }),
    newtabCancel: async () => true,
  });
});
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: native.profile, name: "Alex Rivera", kind: "default" }) },
}));

// Resolve the public lazy modules with fixture preparation, so waiting for the
// page does not measure cold dev-server transforms.
await Promise.all([loadNewTab(), loadNewTabSearch()]);

afterEach(() => {
  themed("zephium");
  preferences.dispose();
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.material;
});

async function setup(settings: Record<string, string> = {}) {
  native.profile = String(BigInt(native.profile) + 1n).padStart(26, "0");
  native.settings = settings;
  native.call.mockImplementation(resourceTestServer(native.profile).call);
  await preferences.init();
  await page.viewport(1320, 860);
  const screen = await render(NewTabLook);
  screen.container.style.cssText = "inline-size:1200px;block-size:780px;padding:6px";
  await expect.poll(() => screen.container.querySelector(".newtab .ui-search")).not.toBeNull();
  return screen;
}

type Screen = Awaited<ReturnType<typeof setup>>;
/** Every running animation has finished or been cancelled; a cancelled one
 *  rejects its `finished` promise, which is not a failure here. */
const settled = () =>
  Promise.all(
    document.getAnimations().map((animation) => animation.finished.catch(() => undefined)),
  );

async function capture(screen: Screen, name: string) {
  await settled();
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    screen.container.style.background = "var(--color-canvas)";
    await settled();
    await page
      .elementLocator(screen.container)
      .screenshot({ path: `../../../../../target/newtab/${name}-${theme}.png` });
  }
}

/** The page's parts as they stand: the pane, the search field and the name. */
function parts(screen: Screen) {
  const box = (selector: string) =>
    screen.container.querySelector(selector)!.getBoundingClientRect();
  return { pane: box(".newtab"), field: box(".ui-search"), name: box(".identity") };
}

const result = (title: string, kind: SearchResult["kind"] = "tab"): SearchResult => ({
  kind,
  title,
  detail: "rust-lang.org",
  icon: null,
  action: { type: "OpenUrl", url: `https://rust-lang.org/${encodeURIComponent(title)}` },
});

test("a saved upper choice still hangs the field from the top", async () => {
  const screen = await setup({ "ui.newtab-search-position": "upper" });
  await expect.element(screen.getByText("Rich Browser", { exact: true })).toBeVisible();
  await expect.element(screen.getByRole("combobox")).toHaveFocus();
  const { pane, field, name } = parts(screen);
  expect(field.top - pane.top).toBeLessThan(12);
  expect(Math.abs(name.left + name.width / 2 - (pane.left + pane.width / 2))).toBeLessThan(1);
  expect(name.top).toBeGreaterThan(field.bottom);
  // The page is its own ground: no picture, no clock and no figures on it.
  expect(screen.container.querySelector(".newtab")!.querySelector("img, canvas, time")).toBeNull();
  await expect.element(screen.getByRole("button", { name: "Customize New Tab" })).toBeVisible();
  await capture(screen, "rest");

  // Over a material the pane still paints its ground.
  document.documentElement.dataset.material = "liquid_glass";
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    screen.container.style.background =
      "linear-gradient(115deg, #2b1c3a, #c2553f 38%, #e9a26b 52%, #2f6b5e 70%, #10222a)";
    await settled();
    expect(getComputedStyle(screen.container.querySelector(".newtab")!).backgroundColor).not.toBe(
      "rgba(0, 0, 0, 0)",
    );
    await page
      .elementLocator(screen.container)
      .screenshot({ path: `../../../../../target/newtab/rest-glass-${theme}.png` });
  }
});

test("by default the field stands under the name in the middle of the page", async () => {
  const screen = await setup();
  await settled();
  const { pane, field, name } = parts(screen);
  const middle = field.top + field.height / 2 - pane.top;
  expect(middle / pane.height).toBeGreaterThan(0.4);
  expect(middle / pane.height).toBeLessThan(0.6);
  // One group: the name sits close over the field, and both are the middle.
  const bar = screen.container.querySelector(".dock .bar")!.getBoundingClientRect();
  expect(bar.top - name.bottom).toBeGreaterThan(28);
  expect(bar.top - name.bottom).toBeLessThan(36);
  expect(Math.abs((name.top + bar.bottom) / 2 - (pane.top + pane.height / 2))).toBeLessThan(3);
  await capture(screen, "centred");

  // The name hangs by its foot: larger text grows it upward, never onto the
  // field, in every density.
  const caption = screen.container.querySelector<HTMLElement>(".identity span")!;
  caption.style.fontSize = "31.5px";
  for (const density of ["compact", "roomy"]) {
    document.documentElement.dataset.density = density;
    await settled();
    const field = screen.container.querySelector(".dock .bar")!.getBoundingClientRect();
    const gap = field.top - parts(screen).name.bottom;
    expect(gap).toBeGreaterThan(28);
    expect(gap).toBeLessThan(36);
  }
  delete document.documentElement.dataset.density;
});

// The protocol session is Chromium's; the media features stand in for the
// person's own system settings.
const emulate = (features: { name: string; value: string }[]) =>
  (cdp() as unknown as { send(method: string, params: object): Promise<unknown> }).send(
    "Emulation.setEmulatedMedia",
    { features },
  );
const opaque = (element: Element) =>
  !/\/\s*0?\.\d|rgba\([^)]*,\s*0(\.\d+)?\)|transparent/u.test(
    getComputedStyle(element).backgroundColor,
  );

test("the glass turns solid wherever transparency is refused, over a picture too", async () => {
  const screen = await setup();
  const input = screen.getByRole("combobox");
  await input.fill("rust");
  await vi.waitFor(() => expect(native.search).toHaveBeenCalled());
  emitNativeEvent("searchChanged", {
    context: native.search.mock.calls.at(-1)![1] as never,
    query: "rust",
    completion: null,
    pending: false,
    results: [result("rust", "search"), result("Rust docs")],
  });
  await expect.element(screen.getByRole("option", { name: /Rust docs/u })).toBeVisible();
  const find = (selector: string) => screen.container.querySelector(selector)!;
  const glass = () => [find(".dock .bar"), find(".dock .sheet")];
  // One wash marks the chosen row: the glide, and nothing under it.
  document.documentElement.dataset.theme = "light";
  expect(getComputedStyle(find(".row.selected")).backgroundColor).toBe("rgba(0, 0, 0, 0)");

  const modes = {
    material: () => (document.documentElement.dataset.material = "none"),
    transparency: () => emulate([{ name: "prefers-reduced-transparency", value: "reduce" }]),
    contrast: () => emulate([{ name: "forced-colors", value: "active" }]),
  };
  try {
    for (const theme of ["dark", "light"])
      for (const wall of [false, true])
        for (const [mode, enter] of Object.entries(modes)) {
          document.documentElement.dataset.theme = theme;
          find(".newtab").classList.toggle("wall", wall);
          delete document.documentElement.dataset.material;
          await emulate([]);
          await enter();
          await settled();
          for (const surface of glass())
            expect(opaque(surface), `${theme} ${wall ? "picture" : "plain"} ${mode}`).toBe(true);
        }
  } finally {
    await emulate([]);
  }
});

test("typing turns the page over to results dropping from the field", async () => {
  const screen = await setup();
  const input = screen.getByRole("combobox");
  await input.fill("rust");
  await vi.waitFor(() => expect(native.search).toHaveBeenCalled());
  const context = native.search.mock.calls.at(-1)![1];
  emitNativeEvent("searchChanged", {
    context: context as never,
    query: "rust",
    completion: null,
    pending: false,
    results: [result("rust", "search"), result("Rust docs"), result("The Rust Book", "history")],
  });
  await expect.element(screen.getByRole("option", { name: /Rust docs/u })).toBeVisible();
  await capture(screen, "search");
});

test("the field's mark opens the engines and shortcuts", async () => {
  const screen = await setup();
  await screen.getByRole("combobox").fill("cats");
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    screen.container.style.background = "var(--color-canvas)";
    await settled();
    await screen.getByRole("button", { name: "Search", exact: true }).click();
    // One menu holds where to search and, under it, the engine.
    await expect.element(page.getByRole("menuitemcheckbox", { name: "Google" })).toBeVisible();
    await expect.element(page.getByRole("menu")).toBeVisible();
    await settled();
    await page.screenshot({ path: `../../../../../target/newtab/engines-${theme}.png` });
    await userEvent.keyboard("{Escape}");
  }
});

test("beside a column of tabs the group stands at the window's centre", async () => {
  const screen = await setup();
  // The column is still sliding in: the page is drawn off to the side of
  // where it will stand, and the group must not take that for its place.
  screen.container.style.translate = "-200px 0";
  await screen.rerender({ byWindow: true });
  screen.container.style.translate = "none";
  const off = (box: DOMRect) => Math.abs(box.left + box.width / 2 - window.innerWidth / 2);
  const bar = () => screen.container.querySelector(".dock .bar")!.getBoundingClientRect();
  await expect.poll(() => off(bar())).toBeLessThanOrEqual(1);
  expect(off(parts(screen).name)).toBeLessThanOrEqual(1);

  // Too narrow to reach it: the field stops short of the page's edge.
  screen.container.style.inlineSize = "660px";
  await expect.poll(() => off(bar())).toBeGreaterThan(1);
  await expect
    .poll(() => {
      const { pane } = parts(screen);
      return bar().left - pane.left;
    })
    .toBeGreaterThanOrEqual(24);
});

test("a narrow pane keeps the field inside the page", async () => {
  const screen = await setup();
  screen.container.style.inlineSize = "660px";
  await expect.element(screen.getByRole("combobox")).toBeVisible();
  const pane = screen.container.querySelector(".newtab")!.getBoundingClientRect();
  const dock = screen.container.querySelector(".bar")!.getBoundingClientRect();
  expect(dock.left).toBeGreaterThan(pane.left);
  expect(dock.right).toBeLessThan(pane.right);
  await capture(screen, "narrow");
});

test.each(["zephium", "paper", "nord", "dracula", "catppuccin"])(
  "the new tab in both modes with %s",
  async (id) => {
    const screen = await setup();
    themed(id);
    for (const theme of ["dark", "light"]) {
      document.documentElement.dataset.theme = theme;
      screen.container.style.background = "var(--color-canvas)";
      await settled();
      await expect.element(screen.getByText("Rich Browser", { exact: true })).toBeVisible();
      const { pane, field } = parts(screen);
      expect(field.left).toBeGreaterThan(pane.left);
      expect(field.right).toBeLessThan(pane.right);
      await page
        .elementLocator(screen.container)
        .screenshot({ path: `../../../../../target/look/themes/${id}-${theme}-newtab-page.png` });
    }
  },
);
