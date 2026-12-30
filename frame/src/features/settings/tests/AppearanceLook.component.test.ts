import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { preferences } from "$domain/preferences";
import AppearanceStage from "./AppearanceStage.svelte";

const native = vi.hoisted(() => ({ settings: {} as Record<string, string> }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key: string) => native.settings[key] ?? null,
    settingSet: async (key: string, value: string) => {
      native.settings[key] = value;
      return { accepted: true, operation_id: null };
    },
  });
});

const shots = "../../../../../target/look/appearance";
const settle = () => new Promise((done) => setTimeout(done, 450));

/** The page is taller than a window: shoot it in pages. */
async function shoot(name: string) {
  const scroller = document.querySelector<HTMLElement>(".settings-content")!;
  for (let part = 0; part * 1100 < scroller.scrollHeight; part++) {
    scroller.scrollTop = part * 1100;
    await new Promise((done) => setTimeout(done, 60));
    await page.screenshot({ path: `${shots}/${name}-${part + 1}.png` });
  }
  scroller.scrollTop = 0;
}

afterEach(() => {
  preferences.dispose();
  delete document.documentElement.dataset.material;
});

const cases: [string, "light" | "dark", string][] = [
  ["zephium", "dark", "liquid_glass"],
  ["zephium", "light", "liquid_glass"],
  ["paper", "light", "none"],
  ["paper", "dark", "none"],
  ["nord", "dark", "liquid_glass"],
  ["nord", "light", "none"],
  ["dracula", "dark", "none"],
  ["dracula", "light", "liquid_glass"],
  ["catppuccin", "dark", "liquid_glass"],
  ["catppuccin", "light", "none"],
];

for (const mode of ["dark", "light"] as const) {
  test(`Folio accent applies to controls in ${mode} without overwriting the theme`, async () => {
    await page.viewport(920, 820);
    native.settings = { appearance: mode, "ui.theme": "nord", "ui.folio-accent": "sky" };
    document.documentElement.dataset.theme = mode;
    await preferences.init();
    const screen = await render(AppearanceStage);
    const option = screen.getByText("Sky", { exact: true }).first();
    await expect.element(option).toBeVisible();
    option.element().scrollIntoView({ block: "center" });
    await settle();
    const root = document.documentElement;
    expect(getComputedStyle(root).getPropertyValue("--color-accent").trim()).toBe(
      mode === "light" ? "#205da9" : "#88baff",
    );
    await page.screenshot({ path: `${shots}/folio-sky-${mode}.png` });
    await screen.getByRole("button", { name: "Accent", exact: true }).click();
    await page.getByRole("option", { name: "Theme accent", exact: true }).click();
    await expect.poll(() => native.settings["ui.folio-accent"]).toBe("auto");
    await expect
      .poll(() => getComputedStyle(root).getPropertyValue("--color-accent").trim())
      .not.toBe(mode === "light" ? "#205da9" : "#88baff");
    expect(native.settings["ui.theme"]).toBe("nord");
  });
}

for (const mode of ["dark", "light"] as const) {
  test(`One's own accent serves ${mode}, leaves no orange behind and is chosen in one place`, async () => {
    await page.viewport(920, 820);
    native.settings = { appearance: mode, "ui.folio-accent": "auto" };
    document.documentElement.dataset.theme = mode;
    await preferences.init();
    const screen = await render(AppearanceStage);
    const root = document.documentElement;
    const token = (name: string) => getComputedStyle(root).getPropertyValue(name).trim();
    await screen.getByRole("button", { name: "Accent", exact: true }).click();
    await page.getByRole("option", { name: "Your own", exact: true }).click();
    // The code is typed in the colour window, behind the dot.
    const dot = page.getByRole("button", { name: /^Hue / });
    await dot.click();
    const hex = page.getByRole("textbox", { name: "HEX", exact: true });
    await hex.fill("#0000ff");
    await expect.poll(() => native.settings["ui.folio-accent"]).toBe("#0000ff");
    if (mode === "light") expect(token("--color-accent")).toBe("#0000ff");
    else expect(token("--color-accent")).not.toBe("#0000ff");
    expect(token("--color-key-soft")).toBe(token("--color-accent"));
    expect(screen.container.querySelectorAll('input[type="color"]')).toHaveLength(0);
    await settle();
    await page.screenshot({ path: `${shots}/own-accent-${mode}.png` });
  });
}

for (const mode of ["dark", "light"] as const) {
  test(`The accent's colour window in ${mode} shows the colour at once and can put it back`, async () => {
    await page.viewport(670, 640);
    native.settings = { appearance: mode, "ui.folio-accent": "lavender" };
    document.documentElement.dataset.theme = mode;
    await preferences.init();
    const screen = await render(AppearanceStage);
    const trigger = screen.getByRole("button", { name: "Accent", exact: true });
    trigger.element().scrollIntoView({ block: "center" });
    await trigger.click();
    await settle();
    await page.screenshot({ path: `${shots}/accent-list-${mode}.png` });
    await page.getByRole("option", { name: "Your own", exact: true }).click();
    const window_ = page.getByRole("dialog", { name: "Custom color" });
    await expect.element(window_).toBeVisible();
    await settle();
    const box = window_.element().getBoundingClientRect();
    expect(box.left).toBeGreaterThanOrEqual(8);
    expect(box.right).toBeLessThanOrEqual(innerWidth - 8);
    expect(box.top).toBeGreaterThanOrEqual(8);
    expect(box.bottom).toBeLessThanOrEqual(innerHeight - 8);
    await page.screenshot({ path: `${shots}/accent-window-670-${mode}.png` });
    await window_.getByRole("button", { name: "Teal", exact: true }).click();
    await expect.poll(() => native.settings["ui.folio-accent"]).toMatch(/^#/);
    const dot = window_.getByRole("button", { name: /^Hue / });
    await dot.click();
    await expect.element(page.getByRole("textbox", { name: "HEX", exact: true })).toBeVisible();
    await settle();
    await page.screenshot({ path: `${shots}/accent-exact-${mode}.png` });
    await userEvent.keyboard("{Escape}");
    await expect.element(window_).toBeVisible();
    await window_.getByRole("button", { name: /Reset/ }).click();
    await expect.poll(() => native.settings["ui.folio-accent"]).toBe("lavender");
    await userEvent.keyboard("{Escape}");
    await expect.element(window_).not.toBeInTheDocument();
    await expect.element(trigger).toHaveFocus();
    // Already one's own: choosing it again opens the window again.
    await trigger.click();
    await page.getByRole("option", { name: "Your own", exact: true }).click();
    await page.getByRole("button", { name: "Close", exact: true }).click();
    await trigger.click();
    await page.getByRole("option", { name: "Your own", exact: true }).click();
    await expect.element(window_).toBeVisible();
  });
}

for (const [id, mode, material] of cases) {
  test(`Appearance in ${id}, ${mode}, ${material}`, async () => {
    await page.viewport(1100, 1200);
    native.settings = { appearance: mode, "ui.theme": id, "ui.material": material };
    document.documentElement.dataset.theme = mode;
    document.documentElement.dataset.material = material;
    await preferences.init();
    await render(AppearanceStage);
    await settle();
    await shoot(`${id}-${mode}-${material}`);
  });
}

test("editing a preset forks it into Custom and writes once it rests", async () => {
  await page.viewport(1100, 1200);
  native.settings = { appearance: "dark", "ui.theme": "nord" };
  document.documentElement.dataset.theme = "dark";
  await preferences.init();
  const screen = await render(AppearanceStage);
  const ground = screen.getByRole("textbox", { name: "Background hex code" });
  await ground.fill("102030");
  await (ground.element() as HTMLInputElement).dispatchEvent(
    new KeyboardEvent("keydown", { key: "Enter", bubbles: true }),
  );
  await expect
    .poll(() => document.documentElement.style.getPropertyValue("--seed-dark-bg"))
    .toBe("#102030");
  expect(native.settings["ui.theme"]).toBe("nord");
  await expect.poll(() => native.settings["ui.theme"], { timeout: 3000 }).toBe("custom");
  expect(JSON.parse(native.settings["ui.theme-custom"]!)).toMatchObject({
    dark: { bg: "#102030" },
    from: "nord",
  });
  await expect.element(screen.getByText("Based on Nord").first()).toBeVisible();
  await settle();
  await page.screenshot({ path: `${shots}/custom-from-nord.png` });
  document.querySelector<HTMLElement>(".settings-content")!.scrollTop = 1000;
  await settle();
  await page.screenshot({ path: `${shots}/custom-from-nord-colors.png` });
  await screen.getByRole("button", { name: "Back to Nord" }).click();
  await expect.poll(() => native.settings["ui.theme"]).toBe("nord");
});

test("a copied theme imports back, and a broken one says so", async () => {
  await page.viewport(1100, 1200);
  native.settings = { appearance: "light", "ui.theme": "dracula" };
  document.documentElement.dataset.theme = "light";
  await preferences.init();
  const screen = await render(AppearanceStage);
  await screen.getByRole("button", { name: "Import" }).click();
  const field = screen.getByRole("textbox", { name: "Theme to import" });
  await field.fill("zephium-theme:v1:bm90IGEgdGhlbWU");
  await screen.getByRole("button", { name: "Use theme" }).click();
  await expect.element(screen.getByText("That isn’t a Rich Browser theme.")).toBeVisible();
  const scroller = document.querySelector<HTMLElement>(".settings-content")!;
  scroller.scrollTop = 900;
  await settle();
  await page.screenshot({ path: `${shots}/import-invalid-light.png` });

  const { palette } = await import("$domain/appearance");
  const shared = palette.encodeShare({
    spec: palette.resolveTheme("gruvbox", "").spec,
    contrast: 80,
  });
  await field.fill(shared);
  await screen.getByRole("button", { name: "Use theme" }).click();
  await expect.poll(() => native.settings["ui.theme"], { timeout: 3000 }).toBe("custom");
  expect(JSON.parse(native.settings["ui.theme-custom"]!)).toMatchObject({ from: "gruvbox" });
  await expect.poll(() => native.settings["ui.theme-contrast"]).toBe("80");
  scroller.scrollTop = 0;
  await settle();
  await shoot("imported-gruvbox-80-light");
});

test("contrast works on top of a preset and never forks it", async () => {
  await page.viewport(1100, 1200);
  native.settings = { appearance: "dark", "ui.theme": "nord", "ui.material": "liquid_glass" };
  document.documentElement.dataset.theme = "dark";
  document.documentElement.dataset.material = "liquid_glass";
  await preferences.init();
  const screen = await render(AppearanceStage);
  const slider = screen.getByRole("slider", { name: "Contrast" });
  (slider.element() as HTMLElement).focus();
  for (let step = 0; step < 3; step++)
    slider.element().dispatchEvent(new KeyboardEvent("keydown", { key: "PageUp", bubbles: true }));
  await expect
    .poll(() => document.documentElement.style.getPropertyValue("--seed-contrast"))
    .toBe("80");
  await expect.poll(() => native.settings["ui.theme-contrast"], { timeout: 3000 }).toBe("80");
  expect(native.settings["ui.theme"]).toBe("nord");
  expect(native.settings["ui.theme-custom"]).toBeUndefined();
  await expect.element(screen.getByText("Based on Nord")).not.toBeInTheDocument();
  const scroller = document.querySelector<HTMLElement>(".settings-content")!;
  scroller.scrollTop = 0;
  await settle();
  await shoot("nord-dark-contrast-80");
});

test("the Studio mode buttons choose the mode by click and by arrow keys", async () => {
  await page.viewport(1100, 1200);
  native.settings = { appearance: "light", "ui.theme": "nord", "ui.material": "liquid_glass" };
  document.documentElement.dataset.theme = "light";
  document.documentElement.dataset.material = "liquid_glass";
  await preferences.init();
  const screen = await render(AppearanceStage);
  const modes = screen.getByRole("group", { name: "Mode" });
  const dark = modes.getByRole("button", { name: "Dark" });
  await dark.click();
  await expect.poll(() => native.settings.appearance).toBe("dark");
  await expect.element(dark).toHaveAttribute("aria-pressed", "true");
  const press = (key: string) =>
    document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  press("ArrowRight");
  await expect.poll(() => native.settings.appearance).toBe("system");
  const system = modes.getByRole("button", { name: "System" });
  await expect.element(system).toHaveAttribute("aria-pressed", "true");
  expect(document.activeElement).toBe(system.element());
  press("ArrowRight");
  await expect.poll(() => native.settings.appearance).toBe("light");
  expect(document.activeElement).toBe(modes.getByRole("button", { name: "Light" }).element());
  await settle();
  await page.screenshot({ path: `${shots}/mode-nord-light-glass.png` });
});

test("the Studio mode buttons fit a narrow window", async () => {
  await page.viewport(520, 900);
  native.settings = { appearance: "system", "ui.theme": "gruvbox", "ui.material": "none" };
  document.documentElement.dataset.theme = "dark";
  document.documentElement.dataset.material = "none";
  await preferences.init();
  await render(AppearanceStage);
  await settle();
  await page.screenshot({ path: `${shots}/mode-gruvbox-system-narrow.png` });
});

test.each(["upper", "center"])(
  "the preview is 186px tall and shows its whole search field at every density: %s",
  async (position) => {
    await page.viewport(1200, 900);
    await render(AppearanceStage);
    const live = () => document.querySelector<HTMLElement>(".live");
    await expect.poll(live).not.toBeNull();
    await preferences.set("ui.newtab-search-position", position);
    for (const density of ["compact", "comfortable", "roomy"]) {
      document.documentElement.dataset.density = density;
      for (const width of [420, 700, 860]) {
        live()!.style.width = `${width}px`;
        const box = live()!.getBoundingClientRect();
        const field = live()!.querySelector(".mock")!.getBoundingClientRect();
        expect(Math.round(box.height)).toBe(186);
        expect(field.bottom, `${density} ${width}`).toBeLessThanOrEqual(box.bottom - 4);
      }
    }
    delete document.documentElement.dataset.density;
    await preferences.set("ui.newtab-search-position", "center");
  },
);
