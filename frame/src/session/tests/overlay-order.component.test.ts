import { commands } from "$shared/ipc/bindings";
import { afterEach, expect, test, vi } from "vitest";
import { hideMenu, showMenu } from "../menu-overlay";
import * as tabLayout from "../tab-layout.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    panelOverlaySet: vi.fn(async () => undefined),
    menuOverlaySet: vi.fn(async () => undefined),
    surfaceRimSet: vi.fn(async () => undefined),
  });
});

const made: HTMLElement[] = [];
const root = document.documentElement;

/** A surface of its own over the bare page. */
function surface(top: number) {
  const element = document.createElement("div");
  element.toggleAttribute("data-surface", true);
  element.style.cssText = `position:fixed;left:40px;top:${top}px;width:300px;height:200px`;
  document.body.append(element);
  made.push(element);
  return element;
}

const through = (element: Element) => element.hasAttribute("data-through");

afterEach(() => {
  made.splice(0).forEach((element) => element.remove());
  delete root.dataset.material;
});

test("two surfaces are never read through one another, in either order", async () => {
  root.dataset.material = "acrylic";
  const first = {},
    second = {};

  // The panel first, then the suggestions beneath it.
  const panel = surface(20);
  tabLayout.showPanel(first, panel);
  await vi.waitFor(() => expect(through(panel)).toBe(true));
  const sheet = surface(60);
  tabLayout.showPanel(second, sheet);
  expect(through(panel)).toBe(false);
  await new Promise((done) => setTimeout(done, 300));
  expect([through(panel), through(sheet)]).toEqual([false, false]);
  // Neither is drawn see-through; the page is still cut away under them.
  expect(vi.mocked(commands.panelOverlaySet).mock.lastCall?.[0]).toBe("see_through");
  tabLayout.hidePanel(second);
  tabLayout.hidePanel(first);
  made.splice(0).forEach((element) => element.remove());

  // The suggestions first, then the panel over them.
  const under = surface(20);
  tabLayout.showPanel(second, under);
  await vi.waitFor(() => expect(through(under)).toBe(true));
  const over = surface(60);
  tabLayout.showPanel(first, over);
  await new Promise((done) => setTimeout(done, 300));
  expect([through(under), through(over)]).toEqual([false, false]);
  tabLayout.hidePanel(first);
  tabLayout.hidePanel(second);
});

test("a theme that changes the rim cuts the open surface again", async () => {
  const sheet = document.createElement("style");
  sheet.textContent =
    "[data-rim]{outline-color:rgb(1,2,3)!important}[data-tone] [data-rim]{outline-color:rgb(4,5,6)!important}";
  document.head.append(sheet);
  made.push(sheet);
  const owner = {};
  tabLayout.showPanel(owner, surface(20));
  await vi.waitFor(() => expect(commands.surfaceRimSet).toHaveBeenLastCalledWith(0x010203));
  await vi.waitFor(() => expect(commands.panelOverlaySet).toHaveBeenCalled());
  vi.mocked(commands.panelOverlaySet).mockClear();
  root.dataset.tone = "other";
  await vi.waitFor(() => expect(commands.surfaceRimSet).toHaveBeenLastCalledWith(0x040506));
  expect(commands.panelOverlaySet).toHaveBeenCalledOnce();
  tabLayout.hidePanel(owner);
  delete root.dataset.tone;
});

test("chrome under a menu is seen while the body takes no pointer", async () => {
  root.dataset.material = "acrylic";
  const tab = document.createElement("button");
  tab.style.cssText = "position:fixed;left:40px;top:0;width:300px;height:40px";
  document.body.append(tab);
  made.push(tab);
  // An open menu leaves the body so; hit testing would then find only html.
  document.body.style.pointerEvents = "none";
  const menu = surface(20);
  const owner = {};
  showMenu(owner, menu);
  expect(through(menu)).toBe(false);
  expect(document.body.style.pointerEvents).toBe("none");
  hideMenu(owner);
  document.body.style.pointerEvents = "";
});

test("a question waiting beneath a panel is not drawn and leaves it see-through", async () => {
  root.dataset.material = "acrylic";
  const owner = {},
    request = {};
  const panel = surface(20);
  tabLayout.showPanel(owner, panel);
  await vi.waitFor(() => expect(through(panel)).toBe(true));
  const question = surface(60);
  tabLayout.showRequestPanel(request, question);
  expect(question.hasAttribute("data-covered")).toBe(true);
  expect(through(panel)).toBe(true);
  tabLayout.hidePanel(request);
  tabLayout.hidePanel(owner);
});
