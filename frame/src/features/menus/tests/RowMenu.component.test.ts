import { beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import * as rowMenu from "$session/row-menu.svelte";
import RowMenu from "../components/RowMenu.svelte";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    surfaceRimSet: async () => {},
    menuOverlaySet: vi.fn(async () => {}) as never,
  });
});

const chosen = vi.fn();
const settled = () => new Promise((done) => setTimeout(done, 60));

beforeEach(() => {
  rowMenu.close();
  chosen.mockClear();
  document.querySelectorAll("[data-test]").forEach((element) => element.remove());
});

/** A focused row that answers a right click with a menu of two. */
function row() {
  const element = document.createElement("button");
  element.dataset.test = "";
  element.style.cssText = "position: fixed; left: 100px; top: 100px; width: 200px; height: 40px";
  document.body.append(element);
  element.addEventListener("contextmenu", (event) =>
    rowMenu.open(
      event,
      element,
      [
        { kind: "item", id: "open", label: "Open" },
        { kind: "item", id: "forget", label: "Forget", danger: true },
      ],
      chosen,
    ),
  );
  element.focus();
  return element;
}
const press = (element: Element, init: MouseEventInit) =>
  element.dispatchEvent(
    new MouseEvent("contextmenu", { bubbles: true, cancelable: true, ...init }),
  );
const menu = () => page.getByRole("menu", { name: "Menu" });

test("a row's menu stands at the pointer, tells its choice once and returns the keyboard", async () => {
  await render(RowMenu);
  const element = row();
  expect(press(element, { button: 2, clientX: 150, clientY: 120 })).toBe(false);
  await expect.element(menu()).toBeInTheDocument();
  await settled();
  const box = menu().element().getBoundingClientRect();
  expect([box.left, box.top]).toEqual([150, 120]);
  await userEvent.keyboard("{ArrowDown}{ArrowDown}{Enter}");
  await expect.element(menu()).not.toBeInTheDocument();
  expect(chosen.mock.calls).toEqual([["forget"]]);
  expect(document.activeElement).toBe(element);
});

test("the menu key opens it under the row, and Escape chooses nothing", async () => {
  await render(RowMenu);
  const element = row();
  press(element, { button: 0, clientX: 0, clientY: 0 });
  await expect.element(menu()).toBeInTheDocument();
  await settled();
  expect(menu().element().getBoundingClientRect().top).toBe(140);
  await userEvent.keyboard("{Escape}");
  await expect.element(menu()).not.toBeInTheDocument();
  expect(chosen).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(element);
});
