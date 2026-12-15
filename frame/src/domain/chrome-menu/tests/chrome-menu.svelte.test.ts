import { afterEach, beforeEach, expect, test, vi } from "vitest";
import type { ChromeMenuView } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";

const native = vi.hoisted(() => ({ host: vi.fn(), answer: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ chromeMenuHost: native.host, chromeMenuAnswer: native.answer });
});
import * as chromeMenu from "../chrome-menu.svelte";

const menu: ChromeMenuView = { x: 1, y: 2, items: [] };
const send = (request: number, shown: ChromeMenuView | null) =>
  emitNativeEvent("chromeMenu", { request, menu: shown });

beforeEach(async () => {
  vi.stubGlobal("window", new EventTarget());
  vi.clearAllMocks();
  native.host.mockResolvedValue(undefined);
  native.answer.mockResolvedValue(undefined);
  await chromeMenu.init();
});
afterEach(() => chromeMenu.dispose());

// Numbers only grow while the window lives, so each test takes its own.
test("an answer goes back once, and only for the menu on screen", () => {
  send(10, menu);
  chromeMenu.choose(9, 0);
  expect(native.answer).not.toHaveBeenCalled();
  chromeMenu.choose(10, 3);
  chromeMenu.choose(10, 3);
  chromeMenu.close(10);
  expect(native.answer.mock.calls).toEqual([[10, 3]]);
  expect(chromeMenu.current()).toBeNull();
});

test("the end of an earlier menu leaves the newer one open", () => {
  send(20, menu);
  send(21, menu);
  send(20, null);
  expect(chromeMenu.current()?.request).toBe(21);
  send(21, null);
  expect(chromeMenu.current()).toBeNull();
  expect(native.answer).not.toHaveBeenCalled();
});

test("a menu that native ended before it arrived is never shown", () => {
  send(30, null);
  send(30, menu);
  expect(chromeMenu.current()).toBeNull();
  send(31, menu);
  expect(chromeMenu.current()?.request).toBe(31);
});

test("giving up tells native, which then opens its own", () => {
  send(40, menu);
  chromeMenu.dispose();
  chromeMenu.dispose();
  expect(native.host.mock.calls).toEqual([[true], [false]]);
  expect(chromeMenu.current()).toBeNull();
  send(41, menu);
  expect(chromeMenu.current()).toBeNull();
});
