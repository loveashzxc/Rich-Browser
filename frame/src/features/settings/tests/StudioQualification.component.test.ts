import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { tick } from "svelte";
import Editor from "../components/appearance/AppearanceEditor.svelte";
import { preferences } from "$domain/preferences";
import { folio } from "$domain/appearance";

// Appearance Studio exercised with real clicks and an IPC-mock counter:
// the preference fixture stands in for the native store, and every
// ui.folio-colors write is counted so a drag can be checked to land as one
// deferred write, not one per pointer move.

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    loginItemStatus: async () => ({ supported: true, enabled: false, needs_approval: false }),
    defaultBrowserStatus: async () => ({ is_default: false, can_request: true }),
    aboutInfo: async () => ({ version: "1.0.5", os: "Windows", arch: "x86_64" }),
    settingGet: async () => null,
    keymapEntries: async () => [],
  });
});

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

const dots = () => [...document.querySelectorAll<HTMLButtonElement>(".dot")];
const folioWrites: string[] = [];

test("Studio: presets, HEX, points, intensity, drag-vs-click, Escape, write count", async () => {
  await page.viewport(1366, 900);
  const originalSet = preferences.set.bind(preferences);
  (preferences as { set: typeof preferences.set }).set = async (key, value) => {
    if (key === "ui.folio-colors") folioWrites.push(value);
    return originalSet(key, value);
  };
  const result = await render(Editor, { onclose: () => {} });
  const panel = document.querySelector<HTMLElement>(".studio-panel")!;
  panel.style.cssText =
    "position:fixed;right:125px;top:89px;width:390px;background:var(--color-menu);border-radius:18px";

  // Preset: Dusk carries three points.
  await page.getByRole("button", { name: "Dusk", exact: true }).click();
  await expect.poll(() => dots().length).toBe(3);

  const grabShadow = getComputedStyle(dots()[1]!).boxShadow;
  expect(grabShadow).toContain("0px 2px 6px");
  expect(grabShadow).not.toContain("0.5px");
  const selected = panel.querySelector<HTMLElement>('.seg button[aria-pressed="true"]')!;
  expect(getComputedStyle(selected).boxShadow).toContain("0px 2px 6px");

  // Middle point: a click opens its picker; an invalid HEX is refused
  // visually and never written, a valid one lands.
  dots()[1]!.click();
  await expect
    .poll(() => document.querySelector("[data-folio-picker]"), { timeout: 5000 })
    .not.toBeNull();
  const hex = page.getByRole("textbox", { name: "HEX" });
  await hex.fill("#zz1234");
  await expect.element(hex).toHaveAttribute("aria-invalid", "true");
  await new Promise((resolve) => setTimeout(resolve, 500));
  expect(preferences.value("ui.folio-colors")).not.toContain("zz1234");
  await hex.fill("#19ce84");
  await expect.poll(() => preferences.value("ui.folio-colors")).toContain("#19ce84");

  // Escape closes the picker and returns focus to the point that opened it.
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await expect
    .poll(() => document.querySelector("[data-folio-picker]"), { timeout: 5000 })
    .toBeNull();
  await expect.poll(() => document.activeElement === dots()[1]).toBe(true);

  // The point limit: three is the most the studio offers.
  await expect.element(page.getByRole("button", { name: "Add color" })).toBeDisabled();

  // Removing the selected (middle) point takes its colour with it.
  await page.getByRole("button", { name: "Remove selected color" }).click();
  await expect.poll(() => dots().length).toBe(2);
  await expect.poll(() => preferences.value("ui.folio-colors")).not.toContain("#19ce84");
  expect(preferences.value("ui.folio-colors")).toContain("#efae65");

  // Adding a point back restores the third, with the studio's own colour.
  await page.getByRole("button", { name: "Add color" }).click();
  await expect.poll(() => dots().length).toBe(3);
  await expect.poll(() => preferences.value("ui.folio-colors")).toContain("#7ca9da");

  // Intensity reaches both ends of its range.
  const range = document.querySelector<HTMLInputElement>('input[type="range"]')!;
  range.value = "0";
  range.dispatchEvent(new Event("input", { bubbles: true }));
  await expect.poll(() => preferences.value("ui.folio-colors")).toContain('"strength":0');
  range.value = "60";
  range.dispatchEvent(new Event("input", { bubbles: true }));
  await expect.poll(() => preferences.value("ui.folio-colors")).toContain('"strength":60');

  // A drag moves the point without opening the picker, and the whole drag
  // lands as a single deferred preference write.
  await new Promise((resolve) => setTimeout(resolve, 600));
  folioWrites.length = 0;
  const before = dots()[0]!.style.left;
  const dot = dots()[0]!;
  const mini = document.querySelector(".mini")!.getBoundingClientRect();
  const start = dot.getBoundingClientRect();
  const at = (x: number, y: number, type: string) =>
    dot.dispatchEvent(
      new PointerEvent(type, {
        bubbles: true,
        cancelable: true,
        pointerId: 1,
        isPrimary: true,
        button: 0,
        clientX: x,
        clientY: y,
      }),
    );
  at(start.left + start.width / 2, start.top + start.height / 2, "pointerdown");
  for (let step = 1; step <= 5; step++) {
    at(
      start.left + ((mini.left + 30 - start.left) * step) / 5,
      start.top + ((mini.top + 30 - start.top) * step) / 5,
      "pointermove",
    );
    await tick();
  }
  at(mini.left + 30, mini.top + 30, "pointerup");
  await expect
    .poll(() => document.querySelector("[data-folio-picker]"), { timeout: 5000 })
    .toBeNull();
  await expect.poll(() => dots()[0]!.style.left !== before).toBe(true);
  await new Promise((resolve) => setTimeout(resolve, 600));
  expect(folioWrites.length).toBe(1);

  // A plain click (no travel) opens the picker instead.
  dots()[0]!.click();
  await expect
    .poll(() => document.querySelector("[data-folio-picker]"), { timeout: 5000 })
    .not.toBeNull();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await expect
    .poll(() => document.querySelector("[data-folio-picker]"), { timeout: 5000 })
    .toBeNull();

  // Reset returns to neutral: no colours, no points.
  await page.getByRole("button", { name: /Reset/ }).click();
  await expect.poll(() => dots().length).toBe(0);
  await expect.poll(() => preferences.value("ui.folio-colors")).toContain('"colors":[]');

  await result.unmount();
  folio.preview(null);
}, 90000);

test("Studio's miniature wears the window's colours, and says how to begin", async () => {
  await render(Editor, { onclose: () => {} });
  await page.getByRole("button", { name: "Neutral", exact: true }).click();
  await expect.element(page.getByText("Choose a color or add your own with “+”")).toBeVisible();
  const mini = document.querySelector(".mini")!;
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    const probe = document.createElement("i");
    probe.style.color = "var(--color-page)";
    document.body.append(probe);
    expect(getComputedStyle(mini, "::before").backgroundColor).toBe(getComputedStyle(probe).color);
    probe.remove();
  }

  await page.getByRole("button", { name: "Lagoon", exact: true }).click();
  await expect.element(page.getByText("Drag a point or click to choose a color")).toBeVisible();
  // A point stands over the miniature's field and still takes the pointer.
  const [dot] = dots();
  const field = document.querySelector(".mini-field")!.getBoundingClientRect();
  dot!.style.left = "50%";
  dot!.style.top = "58.5%";
  expect(document.elementFromPoint(field.x + field.width / 2, field.y + field.height / 2)).toBe(
    dot,
  );
});
