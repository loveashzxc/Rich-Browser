import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { cleanup, render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { emitNativeEvent } from "$shared/testing/native-events";
import { uiCommands } from "$domain/ui-commands";
import type { PageRequestView } from "$shared/ipc/bindings";
import PageRequestCard from "../components/PageRequestCard.svelte";

const native = vi.hoisted(() => ({
  answer: vi.fn(async () => ({ accepted: true, operation_id: null })),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsAnswerPageRequest: native.answer });
});

beforeEach(() => uiCommands.init());
afterEach(async () => {
  await cleanup();
  uiCommands.dispose();
  vi.clearAllMocks();
});

const picture: PageRequestView = {
  kind: "image_text",
  text: "one line",
  language: null,
  unreadable: false,
};

const show = (request: PageRequestView) =>
  render(PageRequestCard, { tab: "a", serial: 3, request });
const card = () => document.querySelector<HTMLElement>("[data-zephium-page-request]")!;
const dismissed = () => expect(native.answer).toHaveBeenCalledWith("a", 3, "dismiss");

test("the text card is one opaque card that takes the keyboard", async () => {
  await show(picture);
  await expect.poll(() => document.activeElement).toBe(card());
  expect(getComputedStyle(card()).backgroundColor).not.toMatch(/\/ 0\.|rgba\(/);
});

test("Escape puts the text away", async () => {
  await show(picture);
  await expect.poll(() => document.activeElement).toBe(card());
  await userEvent.keyboard("{Escape}");
  dismissed();
});

test("a press elsewhere in the chrome puts the text away, one inside does not", async () => {
  const screen = await show(picture);
  await userEvent.click(screen.getByText("one line"));
  expect(native.answer).not.toHaveBeenCalled();
  await userEvent.click(document.body, { position: { x: 2, y: 500 } });
  dismissed();
});

test("a press on the page puts the text away", async () => {
  await show(picture);
  emitNativeEvent("uiCommand", "tab.selection.pageClick");
  await expect.poll(() => native.answer.mock.calls.length).toBe(1);
  dismissed();
});

test("a question of the page's stays for its answer", async () => {
  await show({ kind: "unresponsive" });
  await userEvent.click(document.body, { position: { x: 2, y: 500 } });
  emitNativeEvent("uiCommand", "tab.selection.pageClick");
  await new Promise((done) => setTimeout(done, 50));
  expect(native.answer).not.toHaveBeenCalled();
});
