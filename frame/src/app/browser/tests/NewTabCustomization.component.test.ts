import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { createRawSnippet } from "svelte";
import "$styles/global.css";
import { preferences } from "$domain/preferences";
import { retryImage, newTabImage } from "$session/newtab-background.svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { resourceTestServer } from "$shared/testing/resources/server";
import type { MediaImportV1_Deserialize } from "$shared/ipc/bindings";
import { loadNewTab } from "$features/newtab";
import { loadSettings, handleNativeSection, SettingsNavigation } from "$features/settings";

async function settingsScreen() {
  const { default: Settings } = await loadSettings();
  handleNativeSection("settings.section.newtab");
  const screen = await render(Settings);
  // Settings fills the box it is given; without one its rows cannot be pressed.
  screen.container.style.cssText = "inline-size:1200px;block-size:700px";
  return screen;
}

const native = vi.hoisted(() => ({
  settings: {} as Record<string, string>,
  newTabSave: null as Promise<void> | null,
  profile: "00000000000000000000000901",
  kind: "default",
  import: vi.fn(),
  media: vi.fn(),
}));

// The new tab is drawn here as on macOS; NewTabMaterial covers Windows' caption band.
vi.mock("$shared/platform", () => ({ IS_MAC: true, IS_WINDOWS: false }));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: native.profile, kind: native.kind, name: "Alex" }) },
}));
vi.mock("$domain/resources", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  mediaUrl: native.media,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key) => native.settings[key] ?? null,
    settingSet: async (key, value) => {
      if (key === "tabs.new-page") await native.newTabSave;
      native.settings[key] = value;
      emitNativeEvent("uiCommand", `preference.${key}=${value}`);
      return { accepted: true, operation_id: null };
    },
    mediaImport: native.import,
    resourceCall: (...args) => resourceTestServer(native.profile).call(...args),
  });
});
const digest = "a".repeat(64);
/** A picture of the person's own, unlike the sky's files by name. */
const PIXEL = "data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACwAAAAAAQABAAACAkQBADs=";
const SKY = /sky-(day|night)/;
function imported(kind: "image" | "pdf" = "image"): MediaImportV1_Deserialize {
  return {
    kind: "imported",
    record: {
      id: "00000000000000000000000902",
      revision: "1",
      created_at: "1",
      updated_at: "1",
      trashed: false,
      draft: {
        related: [],
        title: "My image",
        pinned: false,
        content: {
          kind: "media",
          asset: {
            version: 1,
            kind,
            mime: kind === "image" ? "image/png" : "application/pdf",
            bytes: 100,
            digest,
            name: "image.png",
            origin: { kind: "imported" },
            width: 1600,
            height: 900,
          },
        },
      },
    },
  };
}
beforeEach(async () => {
  native.settings = {};
  native.newTabSave = null;
  native.profile = "00000000000000000000000901";
  native.import.mockReset().mockResolvedValue({ status: "ok", data: imported() });
  native.media.mockReset().mockReturnValue("/src/shared/sky/assets/sky-day.avif");
  retryImage();
  await page.viewport(1280, 1000);
});
afterEach(() => {
  preferences.dispose();
  retryImage();
  delete document.documentElement.dataset.theme;
  delete document.documentElement.dataset.material;
});
async function tab() {
  const { default: NewTab } = await loadNewTab();
  const screen = await render(NewTab, {
    search: createRawSnippet(() => ({ render: () => '<input aria-label="Search" />' })),
    oncustomize: () => {},
  });
  screen.container.style.cssText = "inline-size:1200px;block-size:800px";
  return screen;
}
async function chooseImage(screen: Awaited<ReturnType<typeof settingsScreen>>) {
  await screen.getByRole("radio", { name: "Your own image", exact: true }).click();
}

const settled = () => new Promise((done) => requestAnimationFrame(() => setTimeout(done)));
/** Rows the new tab no longer has, by the words their switches carried. */
const GONE = [
  "Wordmark",
  "Ads & trackers blocked",
  "Focused",
  "Show greeting",
  "Use my name in the greeting",
  "Show the time",
  "Clock format",
  "Show what's due on Tasks",
];

test("New Tab's settings offer what the page draws and nothing else, in the page and in search", async () => {
  await preferences.init();
  const settings = await settingsScreen();
  await expect
    .element(settings.getByRole("button", { name: "Search position", exact: true }))
    .toBeVisible();
  await expect
    .element(settings.getByRole("radiogroup", { name: "Background", exact: true }))
    .toBeVisible();
  await expect.element(settings.getByRole("textbox", { name: "New tab URL" })).toBeVisible();
  const words = () => settings.container.textContent ?? "";
  for (const name of [...GONE, "Content", "Figures"]) expect(words()).not.toContain(name);
  // The search field stands in the window's sidebar, beside the page.
  const navigation = await render(SettingsNavigation);
  const search = navigation.getByRole("searchbox", { name: "Search settings" });
  /** The new tab's rows among the search's results. */
  const found = () =>
    [...settings.container.querySelectorAll(".settings-results button")]
      .filter(
        (row) =>
          row.querySelector(".settings-result-section")?.textContent === "Appearance · New Tab",
      )
      .map((row) => row.querySelector("strong")?.textContent);
  // The search does find what stayed, so an empty answer means something.
  await search.fill("Dim");
  await expect.poll(found).toContain("Dim");
  for (const name of GONE) {
    await search.fill(name);
    await settled();
    expect(found(), name).toEqual([]);
  }
  await search.fill("");
});

test("defaults do no image work, and reset restores the page without touching the search engine", async () => {
  native.settings = { "ui.newtab-search-position": "upper", "ui.newtab-wordmark": "false" };
  await preferences.init();
  const ntp = await tab();
  const settings = await settingsScreen();
  const newtab = () => ntp.container.querySelector<HTMLElement>(".newtab")!;
  await expect.poll(() => newtab().dataset.upper).toBe("true");
  expect(native.media).not.toHaveBeenCalled();
  expect(ntp.container.querySelector("img")).toBeNull();
  // A choice an older profile kept is read, and nothing on the page depends on it.
  expect(preferences.value("ui.newtab-wordmark")).toBe("false");
  expect(newtab().textContent).toContain("Rich Browser");
  await preferences.set("search.engine", "google");
  await settings.getByRole("button", { name: "Reset to default", exact: true }).click();
  await expect.poll(() => newtab().dataset.upper).toBe("false");
  expect(preferences.value("ui.newtab-wordmark")).toBe("true");
  expect(preferences.value("search.engine")).toBe("google");
});

test("a custom background uses one sized local image, makes and loads no sky, and dims live", async () => {
  // Every picture the page asks for, in the document or detached from it.
  const asked: string[] = [];
  const source = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, "src")!;
  const set = vi.spyOn(HTMLImageElement.prototype, "src", "set").mockImplementation(function (
    this: HTMLImageElement,
    value: string,
  ) {
    asked.push(value);
    source.set!.call(this, value);
  });
  onTestFinished(() => set.mockRestore());
  performance.clearResourceTimings();
  native.media.mockReturnValue(PIXEL);
  native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
  await preferences.init();
  const ntp = await tab();
  const settings = await settingsScreen();
  await expect.poll(() => ntp.container.querySelector("img")?.naturalWidth ?? 0).toBeGreaterThan(0);
  // The settings beside the page show the same image small, on their own card.
  const onPage = () => native.media.mock.calls.filter(([, , width]) => width !== 320);
  expect(onPage()).toEqual([[native.profile, digest, 2400]]);
  expect([...ntp.container.querySelectorAll("img")].map((img) => img.getAttribute("src"))).toEqual([
    PIXEL,
  ]);
  const painted = [...ntp.container.querySelectorAll("*")].flatMap((element) =>
    [null, "::before", "::after"].map(
      (pseudo) => getComputedStyle(element, pseudo).backgroundImage,
    ),
  );
  const loaded = performance.getEntriesByType("resource").map((entry) => entry.name);
  expect([...asked, ...painted, ...loaded].filter((url) => SKY.test(url))).toEqual([]);
  const image = ntp.container.querySelector("img")!;
  expect(getComputedStyle(image).objectFit).toBe("cover");
  expect(image.decoding).toBe("async");
  await settings.getByRole("switch", { name: "Dim", exact: true }).click();
  await expect.poll(() => ntp.container.querySelector(".dim")).not.toBeNull();
  expect(ntp.container.querySelector("img")).toBe(image);
  expect(onPage()).toHaveLength(1);
  await settings.getByRole("button", { name: "Reset to default", exact: true }).click();
  await expect.poll(() => ntp.container.querySelector("img")).toBeNull();
  expect(preferences.value("ui.newtab-image")).toBe("");
  expect(preferences.value("ui.newtab-dim")).toBe("false");
});

test("native image import commits only the admitted digest, and cancellation keeps the background", async () => {
  await preferences.init();
  const settings = await settingsScreen();
  native.import.mockResolvedValueOnce({ status: "ok", data: { kind: "cancelled" } });
  await chooseImage(settings);
  await expect.poll(() => native.import.mock.calls.length).toBe(1);
  expect(preferences.value("ui.newtab-background")).toBe("sky");
  expect(preferences.value("ui.newtab-image")).toBe("");
  await chooseImage(settings);
  await expect.poll(() => preferences.value("ui.newtab-background")).toBe("image");
  expect(native.import).toHaveBeenLastCalledWith(native.profile);
  expect(preferences.value("ui.newtab-image")).toBe(digest);
});

test("a refused wallpaper save can be retried when another preference write finishes", async () => {
  await preferences.init();
  const settings = await settingsScreen();
  let finishImport!: () => void;
  native.import.mockReturnValueOnce(
    new Promise((resolve) => {
      finishImport = () => resolve({ status: "ok", data: imported() });
    }),
  );
  await chooseImage(settings);

  let finishSave!: () => void;
  native.newTabSave = new Promise((resolve) => (finishSave = resolve));
  const saving = preferences.set("tabs.new-page", "https://example.com/");
  try {
    expect(preferences.saving()).toBe(true);
    finishImport();
    await expect
      .poll(() => settings.container.querySelector(".failure")?.textContent, { timeout: 2000 })
      .toBe("This change could not be verified. Try again.");
    expect(preferences.saving()).toBe(true);
    expect(preferences.value("ui.newtab-background")).toBe("sky");
    expect(preferences.value("ui.newtab-image")).toBe("");
  } finally {
    finishSave();
    await saving;
  }

  await chooseImage(settings);
  await expect.poll(() => preferences.value("ui.newtab-background")).toBe("image");
  expect(preferences.value("ui.newtab-image")).toBe(digest);
  expect(settings.container.querySelector(".failure")).toBeNull();
});

test("non-images and failed imports keep the choice, and switching profile during the picker cannot apply it", async () => {
  await preferences.init();
  const settings = await settingsScreen();
  native.import.mockResolvedValueOnce({ status: "ok", data: imported("pdf") });
  await chooseImage(settings);
  await expect.element(settings.getByRole("alert")).toBeVisible();
  expect(preferences.value("ui.newtab-image")).toBe("");
  native.import.mockRejectedValueOnce(new Error("unavailable"));
  await chooseImage(settings);
  await expect.element(settings.getByRole("alert")).toBeVisible();
  expect(preferences.value("ui.newtab-background")).toBe("sky");
  native.import.mockImplementationOnce(async () => {
    native.profile = "00000000000000000000000903";
    return { status: "ok", data: imported() };
  });
  await chooseImage(settings);
  await expect.poll(() => native.import.mock.calls.length).toBe(3);
  expect(preferences.value("ui.newtab-image")).toBe("");
});

test("a missing or broken image silently restores the page's own ground", async () => {
  native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
  native.media.mockReturnValue("/missing-newtab-image.png");
  await preferences.init();
  const ntp = await tab();
  await expect.poll(() => native.media.mock.calls.length).toBe(1);
  await expect.poll(() => newTabImage()).toBeNull();
  await expect.poll(() => ntp.container.querySelector(".newtab.wall")).toBeNull();
  expect(ntp.container.querySelector("[role=alert]")).toBeNull();
  expect(ntp.container.querySelector("img")).toBeNull();
  expect(ntp.container.querySelector(".veil")).toBeNull();
  // The choice is kept: only this display of it failed.
  expect(preferences.value("ui.newtab-background")).toBe("image");
});

test("settings follow the existing dark and light surfaces", async () => {
  native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
  await preferences.init();
  const settings = await settingsScreen();
  settings.container.style.cssText =
    "inline-size:760px;padding:24px;background:var(--color-canvas)";
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    await page
      .elementLocator(settings.container)
      .screenshot({ path: `../../../../../target/newtab/customization-${theme}.png` });
  }
});

/** The address of the picture the page shows, or null on its own ground. */
const shown = (ntp: Awaited<ReturnType<typeof tab>>) =>
  ntp.container
    .querySelector("img")
    ?.getAttribute("src")
    ?.match(/([a-z]+-(?:light|dark))/)?.[1] ?? null;
const theme = (value: "light" | "dark") => (document.documentElement.dataset.theme = value);

test("a ready background is offered for the theme that is on, and follows it when it has a pair", async () => {
  theme("light");
  await preferences.init();
  const ntp = await tab();
  const settings = await settingsScreen();
  const names = () =>
    [...settings.container.querySelectorAll('[data-setting="ntp.background"] [role=radio]')].map(
      (card) => card.textContent?.trim(),
    );
  await expect.poll(() => names().length).toBe(11);
  expect(names()).toContain("Marble");
  expect(names()).not.toContain("Eclipse");
  expect(shown(ntp)).toBeNull();
  await settings.getByRole("radio", { name: "Paper layers", exact: true }).click();
  await expect.poll(() => shown(ntp)).toBe("paper-light");
  // The browser's own picture is not measured, softened or dimmed.
  const newtab = ntp.container.querySelector<HTMLElement>(".newtab")!;
  expect(newtab.dataset.ink).toBeUndefined();
  expect(ntp.container.querySelector(".veil, .dim")).toBeNull();
  expect(native.media).not.toHaveBeenCalledWith(expect.anything(), "paper-light", 2400);
  theme("dark");
  await expect.poll(() => shown(ntp)).toBe("paper-dark");
  await expect.poll(() => names().length).toBe(9);
  expect(names()).toContain("Eclipse");
  expect(names()).not.toContain("Marble");
});

test("a one-theme background waits for its theme, is remembered, and says so", async () => {
  theme("light");
  native.settings = { "ui.newtab-background": "marble-light" };
  await preferences.init();
  const ntp = await tab();
  const settings = await settingsScreen();
  await expect.poll(() => shown(ntp)).toBe("marble-light");
  expect(settings.container.querySelector(".waiting")).toBeNull();
  theme("dark");
  await expect.poll(() => shown(ntp)).toBeNull();
  expect(ntp.container.querySelector(".newtab.wall")).toBeNull();
  expect(preferences.value("ui.newtab-background")).toBe("marble-light");
  await expect
    .poll(() => settings.container.querySelector(".waiting")?.textContent?.trim())
    .toContain("“Marble” appears when Rich Browser is light.");
  expect(settings.container.querySelector("[aria-checked=true][role=radio]")).toBeNull();
  theme("light");
  await expect.poll(() => shown(ntp)).toBe("marble-light");
});

test("the private note takes the full ink over a picture", async () => {
  native.kind = "incognito";
  onTestFinished(() => void (native.kind = "default"));
  theme("light");
  native.settings = { "ui.newtab-background": "plaster-light" };
  await preferences.init();
  const ntp = await tab();
  await expect.poll(() => shown(ntp)).toBe("plaster-light");
  const note = ntp.container.querySelector<HTMLElement>(".note")!;
  const probe = document.body.appendChild(document.createElement("i"));
  probe.style.color = "var(--color-text)";
  expect(getComputedStyle(note).color).toBe(getComputedStyle(probe).color);
  probe.remove();
});

test("a person's image survives a ready background, and both ways back work", async () => {
  theme("dark");
  native.media.mockReturnValue(PIXEL);
  native.settings = { "ui.newtab-background": "image", "ui.newtab-image": digest };
  await preferences.init();
  const ntp = await tab();
  const settings = await settingsScreen();
  const src = () => ntp.container.querySelector("img")?.getAttribute("src");
  await expect.poll(src).toBe(PIXEL);
  await settings.getByRole("radio", { name: "Contour lines", exact: true }).click();
  await expect.poll(() => shown(ntp)).toBe("relief-dark");
  expect(preferences.value("ui.newtab-image")).toBe(digest);
  expect(settings.container.textContent).not.toContain("Choose image…");
  // The kept image comes back without asking for a file again.
  await settings.getByRole("radio", { name: "Your own image", exact: true }).click();
  await expect.poll(src).toBe(PIXEL);
  expect(native.import).not.toHaveBeenCalled();
  await settings.getByRole("radio", { name: "Rich Browser background", exact: true }).click();
  await expect.poll(src).toBeUndefined();
});

test("a ready background that does not load leaves the ordinary page, and arrows only move the focus", async () => {
  theme("light");
  native.settings = { "ui.newtab-background": "fan-light" };
  await preferences.init();
  const ntp = await tab();
  await expect.poll(() => shown(ntp)).toBe("fan-light");
  ntp.container.querySelector("img")!.dispatchEvent(new Event("error"));
  await expect.poll(() => newTabImage()).toBeNull();
  await expect.poll(() => ntp.container.querySelector(".newtab.wall")).toBeNull();
  expect(preferences.value("ui.newtab-background")).toBe("fan-light");
  const settings = await settingsScreen();
  const fan = settings.getByRole("radio", { name: "Paper fan", exact: true });
  await expect.element(fan).toBeVisible();
  (fan.element() as HTMLElement).focus();
  fan.element().dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
  expect(document.activeElement?.textContent?.trim()).toBe("Watercolor");
  expect(preferences.value("ui.newtab-background")).toBe("fan-light");
  // Choosing it again tries the file again.
  await fan.click();
  await expect.poll(() => newTabImage()?.digest).toBe("fan-light");
});
