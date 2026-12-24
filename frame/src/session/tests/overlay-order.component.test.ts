import { afterEach, expect, test, vi } from "vitest";
import * as tabLayout from "../tab-layout.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ panelOverlaySet: vi.fn(async () => undefined) });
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

test("a question waiting beneath a see-through panel turns it solid", async () => {
  root.dataset.material = "acrylic";
  const owner = {},
    request = {};
  const panel = surface(20);
  tabLayout.showPanel(owner, panel);
  await vi.waitFor(() => expect(through(panel)).toBe(true));
  tabLayout.showRequestPanel(request, surface(60));
  expect(through(panel)).toBe(false);
  tabLayout.hidePanel(request);
  tabLayout.hidePanel(owner);
});
