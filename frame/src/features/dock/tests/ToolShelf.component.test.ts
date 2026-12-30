import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import * as notices from "$session/notice.svelte";
import * as toolsSession from "$session/tools.svelte";
import { preferences } from "$domain/preferences";
import { emitNativeEvent } from "$shared/testing/native-events";
import type { ProfilesView } from "$shared/ipc/bindings";
import ToolShelf from "../components/ToolShelf.svelte";

const native = vi.hoisted(() => ({
  run: vi.fn(async () => ({ accepted: true, operation_id: null })),
  toolsMenu: vi.fn(async () => true),
  profiles: vi.fn(async () => ({ status: "ok" as const, data: null as ProfilesView | null })),
  switchTo: vi.fn(async () => ({ accepted: true, operation_id: null })),
  closeWindow: vi.fn(async () => undefined),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({ close: native.closeWindow }),
}));

const names = (root: HTMLElement) =>
  [...root.querySelectorAll(".shelf-item")].map((item) =>
    item.querySelector(":scope > span:not(.ui-menu-icon, .shelf-keys)")?.textContent?.trim(),
  );

const avatar = { style: "initials" as const, color: 1, symbol: 0, revision: 0 };
const ROSTER: ProfilesView = {
  current: "p1",
  private: false,
  profiles: [
    { id: "p1", name: "Personal", kind: "default", avatar },
    { id: "p2", name: "Work", kind: "named", avatar: { ...avatar, color: 4 } },
  ],
};

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    runCommand: native.run,
    toolsMenuPopup: native.toolsMenu,
    profilesGet: native.profiles,
    profilesSwitch: native.switchTo,
    settingGet: async () => null,
    sidebarSetHidden: async () => {},
    surfaceRimSet: async () => {},
    sidebarPeek: async () => {},
    sidebarSetWidth: vi.fn(async () => undefined),
  });
});

test("the tools stay out of reach until the case is pressed", async () => {
  const screen = await render(ToolShelf);
  // The stack grows upward out of the case, so it needs room above it.
  screen.container.style.paddingBlockStart = "280px";
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  const tools = screen.getByRole("button", { name: "Tools", exact: true });

  // Inert, so the stack is neither clickable nor tabbable while concealed,
  // and hovering the case is not a request for it.
  expect(stack.inert).toBe(true);
  await tools.hover();
  expect(stack.inert).toBe(true);

  await tools.click();
  await expect.poll(() => stack.inert).toBe(false);
  await expect.element(tools).toHaveAttribute("aria-expanded", "true");

  // Picking one puts the stack away; the panel it opened is the answer now.
  await screen.getByRole("menuitem", { name: "Notes", exact: true }).click();
  await expect.poll(() => stack.inert).toBe(true);
  await expect.poll(() => screen.container.querySelector(".case-lit")).not.toBeNull();

  await tools.click();
  await expect.poll(() => stack.inert).toBe(false);
  await expect
    .element(screen.getByRole("menuitem", { name: "Notes", exact: true }))
    .toHaveAttribute("aria-current", "true");
});

test("reduced motion removes the closed stack's visibility delay", async () => {
  const previous = document.documentElement.dataset.reduceMotion;
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "280px";
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  const delays = () =>
    getComputedStyle(stack)
      .transitionDelay.split(",")
      .map((value) => value.trim());
  try {
    delete document.documentElement.dataset.reduceMotion;
    if (matchMedia("(prefers-reduced-motion: reduce)").matches)
      expect(delays().every((delay) => delay === "0s")).toBe(true);
    else expect(delays().some((delay) => Number.parseFloat(delay) > 0)).toBe(true);
    const trigger = screen.getByRole("button", { name: /^Tools/ });
    await trigger.click();
    await expect.poll(() => stack.inert).toBe(false);
    document.documentElement.dataset.reduceMotion = "true";
    await trigger.click();
    await expect.poll(() => stack.inert).toBe(true);
    expect(delays().every((delay) => delay === "0s")).toBe(true);
  } finally {
    if (previous === undefined) delete document.documentElement.dataset.reduceMotion;
    else document.documentElement.dataset.reduceMotion = previous;
  }
});

test("the profile opens on a switcher of who you are, then the tools", async () => {
  native.profiles.mockResolvedValueOnce({ status: "ok" as const, data: ROSTER });
  await page.viewport(1200, 800);
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "480px";
  const tools = screen.getByRole("button", { name: /^Tools/ });
  await expect.element(tools).toHaveAttribute("aria-haspopup", "menu");
  await expect
    .poll(() => screen.container.querySelector(".shelf-me-name")?.textContent)
    .toBe("Personal");
  expect(names(screen.container)).toEqual([
    "Notes",
    "Tasks",
    "Time",
    "History",
    "Downloads",
    "Bookmarks",
    "Settings",
  ]);
  // Nearest the case settles first, so each row's step counts from the foot.
  const steps = [...screen.container.querySelectorAll<HTMLElement>(".shelf-item, .shelf-head")].map(
    (item) => Number(item.style.getPropertyValue("--step")),
  );
  expect(steps).toEqual([7, 6, 5, 4, 3, 2, 1, 0]);
  expect(screen.container.textContent).not.toContain("Manage Profiles");
  // The account is not this profile's: it lives on the New Tab page and in Work.
  expect(screen.getByRole("menuitem", { name: /^Account|^Sign in/u }).query()).toBeNull();

  await tools.click();
  await screen.getByRole("menuitem", { name: "Switch to Work" }).click();
  expect(native.switchTo).toHaveBeenCalledWith("p2");
  await tools.click();
  await screen.getByRole("menuitem", { name: "New Incognito Window" }).click();
  expect(native.run).toHaveBeenLastCalledWith("window.newPrivate");
  await tools.click();
  await screen.getByRole("menuitem", { name: /^Personal — / }).click();
  expect(native.run).toHaveBeenLastCalledWith("settings.profiles");

  await tools.click({ button: "right" });
  expect(native.toolsMenu).toHaveBeenCalledOnce();
});

test("with one profile the head is you alone, and a private window beside you", async () => {
  native.profiles.mockResolvedValueOnce({
    status: "ok" as const,
    data: { ...ROSTER, profiles: ROSTER.profiles.slice(0, 1) },
  });
  const screen = await render(ToolShelf);
  await expect
    .poll(() => screen.container.querySelector(".shelf-me-name")?.textContent)
    .toBe("Personal");
  const chips = [...screen.container.querySelectorAll(".shelf-chip")];
  expect(chips.map((chip) => chip.getAttribute("aria-label"))).toEqual(["New Incognito Window"]);
});

test("the private chip becomes the way back while the private window is set aside", async () => {
  native.profiles.mockResolvedValueOnce({
    status: "ok" as const,
    data: { ...ROSTER, private_tabs: 2 },
  });
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "480px";
  await expect
    .poll(() => screen.container.querySelector(".shelf-private")?.getAttribute("aria-label"))
    .toBe("Back to private window");
  await screen.getByRole("button", { name: /^Tools/ }).click();
  const chip = screen.getByRole("menuitem", { name: "Back to private window" });
  await expect.element(chip).toHaveAttribute("data-aside", "true");
  await chip.click();
  expect(native.run).toHaveBeenLastCalledWith("window.newPrivate");
});

test("a feature switched off takes its tool out, and an empty group its rule", async () => {
  await preferences.init();
  const screen = await render(ToolShelf);
  for (const feature of ["notes", "tasks", "time"])
    emitNativeEvent("uiCommand", `preference.${feature}.enabled=false`);
  await expect
    .poll(() => names(screen.container))
    .toEqual(["History", "Downloads", "Bookmarks", "Settings"]);
  expect(screen.container.querySelectorAll(".shelf-rule")).toHaveLength(2);
  for (const feature of ["notes", "tasks", "time"])
    emitNativeEvent("uiCommand", `preference.${feature}.enabled=true`);
  preferences.dispose();
});

test("at rail width a notice is its glyph on the case, and then it goes", async () => {
  const screen = await render(ToolShelf, { compact: true });
  screen.container.style.cssText = "padding:24px;inline-size:96px;background:var(--color-chrome)";
  expect(screen.container.querySelector(".pip")).toBeNull();

  notices.show("Link copied");
  await expect.element(screen.getByRole("status")).toHaveTextContent("Link copied");
  await new Promise((resolve) => setTimeout(resolve, 400));
  await page
    .elementLocator(screen.container)
    .screenshot({ path: "../../../../../target/time/pip-link.png" });

  notices.show("Download started", "download");
  await expect.element(screen.getByRole("status")).toHaveTextContent("Download started");
  await expect.poll(() => screen.container.querySelector(".pip"), { timeout: 4000 }).toBeNull();
});

test("expanded, the case carries no glyph; the sidebar's own notice speaks", async () => {
  const screen = await render(ToolShelf);
  notices.show("Link copied");
  await new Promise((resolve) => setTimeout(resolve, 50));
  expect(screen.container.querySelector(".pip")).toBeNull();
});

test("a press on the page, which takes focus away, puts the stack away", async () => {
  const screen = await render(ToolShelf);
  screen.container.style.paddingBlockStart = "280px";
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await expect.poll(() => stack.inert).toBe(false);
  window.dispatchEvent(new FocusEvent("blur"));
  await expect.poll(() => stack.inert).toBe(true);
});

test("the wide menu hangs under the band and its person glyph is 29px", async () => {
  const screen = await render(ToolShelf, { props: { menu: true, roomy: true } });
  // Stand the shelf in a band 86px tall, as the top bar is at this density:
  // the menu must open at the band's bottom + 3 (89), not under the case.
  const band = document.createElement("div");
  band.dataset.topChrome = "";
  band.style.height = "86px";
  screen.container.parentElement?.append(band);
  band.append(screen.container);
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await expect.poll(() => stack.inert).toBe(false);
  const bandBottom = band.getBoundingClientRect().bottom;
  // The opening motion starts 6px up and settles onto the band's bottom + 3.
  await expect
    .poll(() => Math.abs(stack.getBoundingClientRect().top - (bandBottom + 3)))
    .toBeLessThanOrEqual(2);
  expect(stack.style.maxHeight).toBe(`${window.innerHeight - Math.round(bandBottom) - 3 - 12}px`);
  const glyph = screen.container.querySelector<HTMLElement>(".person-glyph svg");
  expect(glyph?.getBoundingClientRect().width).toBeGreaterThanOrEqual(28.5);
});

test("the wide menu names its places, then the extra tools and the foot", async () => {
  const ontabs = vi.fn();
  const screen = await render(ToolShelf, { props: { menu: true, roomy: true, ontabs } });
  screen.container.style.paddingBlockStart = "480px";
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  const tools = screen.getByRole("button", { name: /^Tools/ });
  await tools.click();
  await expect.poll(() => stack.inert).toBe(false);
  expect(names(screen.container)).toEqual([
    "Open tabs",
    "Bookmarks",
    "History",
    "Downloads",
    "Extensions",
    "Notes",
    "Tasks",
    "Time",
    "Performance",
    "Settings",
    "Help",
    "Quit Rich Browser",
  ]);
  expect(screen.container.textContent).toContain("More tools");
  expect(screen.container.textContent).toContain("Profile");
  expect(screen.container.querySelector(".shelf-close")).not.toBeNull();

  await screen.getByRole("menuitem", { name: "Open tabs" }).click();
  expect(ontabs).toHaveBeenCalledOnce();
  await tools.click();
  await screen.getByRole("menuitem", { name: "Extensions" }).click();
  expect(toolsSession.activePanel()).toBe("extensions");
  toolsSession.close();
  await tools.click();
  await screen.getByRole("menuitem", { name: "Quit Rich Browser" }).click();
  expect(native.closeWindow).toHaveBeenCalledOnce();
});

test("the wide menu is 320px, its lines share one inset, and a long name stays inside", async () => {
  native.profiles.mockResolvedValueOnce({
    status: "ok",
    data: {
      ...ROSTER,
      profiles: [
        { ...ROSTER.profiles[0]!, name: "A profile with a very long name that cannot fit" },
        ROSTER.profiles[1]!,
      ],
    },
  });
  await page.viewport(900, 900);
  const screen = await render(ToolShelf, { props: { menu: true, roomy: true } });
  const stack = screen.container.querySelector<HTMLElement>(".shelf-stack")!;
  await screen.getByRole("button", { name: /^Tools/ }).click();
  await expect.poll(() => stack.inert).toBe(false);
  expect(stack.offsetWidth).toBe(320);
  expect(stack.scrollWidth).toBeLessThanOrEqual(stack.clientWidth);
  const lines = [...stack.querySelectorAll<HTMLElement>(".shelf-rule, .shelf-heading")];
  expect(lines).toHaveLength(4);
  expect(new Set(lines.map((line) => `${line.offsetLeft} ${line.offsetWidth}`)).size).toBe(1);
  expect(getComputedStyle(stack.querySelector(".shelf-me")!).borderBottomWidth).toBe("0px");
});
