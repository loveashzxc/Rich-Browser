import { beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { PageMenuCommandView, PageMenuItemView, PageMenuView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import PageMenu from "../components/PageMenu.svelte";

const native = vi.hoisted(() => ({ host: vi.fn(), answer: vi.fn(), overlay: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pageMenuHost: native.host,
    pageMenuAnswer: native.answer,
    surfaceRimSet: async () => {},
    menuOverlaySet: native.overlay,
  });
});

const item = (
  command: PageMenuCommandView,
  rest: Partial<PageMenuItemView> = {},
): PageMenuItemView => ({
  command,
  parent: null,
  label: null,
  checked: null,
  selectable: true,
  ...rest,
});
const view = (rest: Partial<PageMenuView> = {}): PageMenuView => ({
  request: 7,
  x: 60,
  y: 80,
  items: [item("save_image"), item("copy_image"), item("reload"), item("inspect")],
  ...rest,
});

const menu = () => page.getByRole("menu", { name: "Page menu" });
const panel = () => menu().element().getBoundingClientRect();
const focused = () => document.activeElement?.textContent?.trim();

async function sized(width: number, height: number) {
  await page.viewport(width, height);
  // The window's own resize event is the frame after; it would close a menu.
  await new Promise((done) => requestAnimationFrame(() => setTimeout(done, 50)));
}

beforeEach(async () => {
  vi.clearAllMocks();
  native.host.mockResolvedValue(undefined);
  native.answer.mockResolvedValue(undefined);
  native.overlay.mockResolvedValue(undefined);
  await sized(900, 600);
});

async function opened(rest: Partial<PageMenuView> = {}) {
  const screen = await render(PageMenu);
  await expect.poll(() => native.host.mock.calls).toEqual([[true]]);
  emitNativeEvent("pageMenu", view(rest));
  await expect.element(menu()).toBeInTheDocument();
  await expect.poll(() => menu().element().contains(document.activeElement)).toBe(true);
  // Torn down sooner, its outside-press layer would arm in the next test.
  await new Promise((done) => setTimeout(done, 30));
  return screen;
}

test("native hears the menu is ready once it can be seen, and when it is gone", async () => {
  const screen = await render(PageMenu);
  await expect.poll(() => native.host.mock.calls).toEqual([[true]]);
  expect(document.querySelector('[role="menu"]')).toBeNull();
  await screen.unmount();
  expect(native.host.mock.calls).toEqual([[true], [false]]);
  emitNativeEvent("pageMenu", view());
  expect(document.querySelector('[role="menu"]')).toBeNull();
});

test("a compact menu sends the original native index from the keyboard", async () => {
  await opened({
    items: [
      item("open_link_in_new_tab"),
      item("save_link"),
      item("copy_link_address"),
      item("open_image_in_new_tab"),
      item("save_image"),
      item("copy_image"),
      item("copy_image_address"),
      item("copy"),
      item("inspect"),
    ],
  });
  const tools = page.getByRole("menuitem", { name: "More tools" });
  await expect.element(tools).toHaveAttribute("aria-expanded", "false");
  await userEvent.keyboard(
    "{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}{ArrowRight}",
  );
  await expect.element(tools).toHaveAttribute("aria-expanded", "true");
  await userEvent.keyboard("{ArrowDown}{Enter}");
  expect(native.answer.mock.calls).toEqual([[7, 1, true]]);
});

test("the panel stands at the click, and the page is cut to exactly that", async () => {
  await opened();
  const box = panel();
  expect([box.left, box.top]).toEqual([60, 80]);
  await expect
    .poll(() => native.overlay.mock.lastCall)
    .toEqual(["solid", 60, 80, Math.round(box.width), Math.round(box.height), 22]);
  emitNativeEvent("pageMenu", null);
  await expect.element(menu()).not.toBeInTheDocument();
  expect(native.overlay.mock.lastCall).toEqual(["closed", 0, 0, 0, 0, 0]);
  expect(native.answer).not.toHaveBeenCalled();
});

for (const [name, at] of [
  ["right", { x: 890, y: 80 }],
  ["bottom", { x: 60, y: 590 }],
  ["corner", { x: 899, y: 599 }],
] as const)
  test(`the panel stays in the window at its ${name}`, async () => {
    await opened(at);
    const box = panel();
    expect(box.left).toBeGreaterThanOrEqual(8);
    expect(box.top).toBeGreaterThanOrEqual(8);
    expect(box.right).toBeLessThanOrEqual(892);
    expect(box.bottom).toBeLessThanOrEqual(592);
    if (name !== "bottom") expect(box.right).toBeLessThanOrEqual(at.x);
    if (name !== "right") expect(box.bottom).toBeLessThanOrEqual(at.y);
  });

test("a list taller than the window scrolls inside it", async () => {
  await sized(500, 180);
  await opened();
  const box = panel();
  expect(box.top).toBeGreaterThanOrEqual(8);
  expect(box.bottom).toBeLessThanOrEqual(172);
  expect(menu().element().scrollHeight).toBeGreaterThan(menu().element().clientHeight);
});

test("a choice goes back as the request and the row's number, once", async () => {
  await opened();
  const row = page.getByRole("menuitem", { name: "Copy Image" });
  const element = row.element() as HTMLElement;
  await row.click();
  await expect.element(menu()).not.toBeInTheDocument();
  element.click();
  expect(native.answer.mock.calls).toEqual([[7, 1, true]]);
});

test("the keyboard walks the rows and chooses", async () => {
  await opened();
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(focused).toContain("Save Image");
  await userEvent.keyboard("{ArrowDown}");
  await expect.poll(focused).toContain("Copy Image");
  await userEvent.keyboard("{End}");
  await expect.poll(focused).toContain("Inspect Element");
  await userEvent.keyboard("{Home}");
  await expect.poll(focused).toContain("Save Image");
  await userEvent.keyboard("{Enter}");
  await expect.element(menu()).not.toBeInTheDocument();
  expect(native.answer.mock.calls).toEqual([[7, 0, true]]);
});

for (const [name, close] of [
  ["Escape", () => userEvent.keyboard("{Escape}")],
  ["the menu key", () => userEvent.keyboard("{ContextMenu}")],
  ["Shift+F10", () => userEvent.keyboard("{Shift>}{F10}{/Shift}")],
  [
    "a press beside it",
    () =>
      document.documentElement.dispatchEvent(
        new PointerEvent("pointerdown", { bubbles: true, button: 0, clientX: 880, clientY: 20 }),
      ),
  ],
  [
    "a scroll beside it",
    () => document.body.dispatchEvent(new WheelEvent("wheel", { bubbles: true })),
  ],
] as const)
  test(`${name} closes it, and the page has its keyboard back`, async () => {
    await opened();
    await close();
    await expect.element(menu()).not.toBeInTheDocument();
    expect(native.answer.mock.calls).toEqual([[7, null, true]]);
  });

test("a scroll inside it moves the list", async () => {
  await opened();
  menu()
    .element()
    .dispatchEvent(new WheelEvent("wheel", { bubbles: true }));
  await new Promise((done) => setTimeout(done, 50));
  await expect.element(menu()).toBeInTheDocument();
  expect(native.answer).not.toHaveBeenCalled();
});

test("a menu native ends as soon as it opened leaves nothing behind", async () => {
  await render(PageMenu);
  await expect.poll(() => native.host.mock.calls).toEqual([[true]]);
  emitNativeEvent("pageMenu", view());
  await expect.element(menu()).toBeInTheDocument();
  emitNativeEvent("pageMenu", null);
  await expect.element(menu()).not.toBeInTheDocument();
  await new Promise((done) => setTimeout(done, 100));
  expect(native.overlay.mock.lastCall?.[0] ?? "closed").toBe("closed");
  expect(document.body.style.pointerEvents).not.toBe("none");
  expect(native.answer).not.toHaveBeenCalled();
});

test("a page that moved on takes the menu, and nothing is answered for it", async () => {
  await opened();
  const element = page.getByRole("menuitem", { name: "Reload" }).element() as HTMLElement;
  emitNativeEvent("pageMenu", null);
  await expect.element(menu()).not.toBeInTheDocument();
  element.click();
  expect(native.answer).not.toHaveBeenCalled();
});

test("a newer menu replaces the one on screen", async () => {
  await opened();
  emitNativeEvent("pageMenu", view({ request: 8, x: 200, y: 150, items: [item("back")] }));
  await expect.element(page.getByRole("menuitem", { name: "Back" })).toBeInTheDocument();
  expect(document.querySelectorAll('[role="menu"]').length).toBe(1);
  expect(panel().left).toBe(200);
  await page.getByRole("menuitem", { name: "Back" }).click();
  expect(native.answer.mock.calls).toEqual([[8, 0, true]]);
});

test("extensions open under their own row and stay in the window", async () => {
  await opened({
    y: 560,
    items: [
      item("reload"),
      item("extension", { label: "Notes", selectable: false }),
      item("extension", { label: "Clip page", parent: 1 }),
      item("extension", { label: "Translate" }),
      item("inspect"),
    ],
  });
  const head = page.getByRole("menuitem", { name: "Extensions" });
  await expect.element(head).toHaveAttribute("aria-expanded", "false");
  await userEvent.keyboard("{ArrowDown}{ArrowDown}{ArrowRight}");
  await expect.element(head).toHaveAttribute("aria-expanded", "true");
  await expect.element(page.getByRole("menuitem", { name: "Translate" })).toBeVisible();
  await expect.poll(() => panel().bottom).toBeLessThanOrEqual(592);
  await expect
    .poll(() => native.overlay.mock.lastCall)
    .toEqual([
      "solid",
      Math.round(panel().left),
      Math.round(panel().top),
      Math.round(panel().width),
      Math.round(panel().height),
      22,
    ]);
  await userEvent.keyboard("{ArrowDown}{ArrowRight}{ArrowDown}");
  await expect.poll(focused).toBe("Clip page");
  await userEvent.keyboard("{ArrowLeft}");
  await expect.poll(focused).toBe("Notes");
  expect(native.answer).not.toHaveBeenCalled();
  await userEvent.keyboard("{ArrowRight}{ArrowDown}{Enter}");
  expect(native.answer.mock.calls).toEqual([[7, 2, true]]);
});

for (const mode of ["light", "dark"] as const)
  for (const density of ["compact", "normal", "roomy"] as const)
    test(`it wears the ${mode} theme at ${density} density`, async () => {
      const root = document.documentElement;
      root.dataset.theme = mode;
      root.dataset.density = density;
      try {
        await opened({ items: [item("loop", { checked: true }), item("copy"), item("inspect")] });
        const style = getComputedStyle(menu().element());
        const wanted = document.createElement("i");
        wanted.style.background = "var(--color-float)";
        wanted.style.color = "var(--color-text)";
        document.body.append(wanted);
        expect(style.backgroundColor).toBe(getComputedStyle(wanted).backgroundColor);
        const row = page.getByRole("menuitem", { name: "Copy" }).element();
        expect(getComputedStyle(row).color).toBe(getComputedStyle(wanted).color);
        wanted.remove();
        const icon = row.querySelector(".ui-menu-icon")!.getBoundingClientRect();
        const hint = row.querySelector(".ui-menu-hint")!.getBoundingClientRect();
        expect(icon.right).toBeLessThan(hint.left);
        await expect
          .element(page.getByRole("menuitemcheckbox", { name: "Loop" }))
          .toHaveAttribute("aria-checked", "true");
        await page.screenshot({
          path: `../../../../../target/look/page-menu/${mode}-${density}.png`,
        });
      } finally {
        delete root.dataset.theme;
        delete root.dataset.density;
      }
    });
