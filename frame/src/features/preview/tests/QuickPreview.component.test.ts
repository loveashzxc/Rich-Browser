import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import QuickPreview from "../components/QuickPreview.svelte";

const close = vi.hoisted(() => vi.fn());
const activate = vi.hoisted(() => vi.fn());

vi.mock("$domain/tabs", () => ({
  tabs: { tabs: () => [{ id: "look", url: "https://b.example/peek" }], close, activate },
}));

const look = { tab: "look", x: 8, y: 60, width: 320, height: 200 };

test("the look names its address, keeps the live tab or closes, and returns focus", async () => {
  const before = document.body.appendChild(document.createElement("button"));
  before.focus();
  const screen = await render(QuickPreview, { look });
  const dialog = page.getByRole("dialog", { name: "Quick look" });
  await expect.element(dialog).toHaveTextContent("https://b.example/peek");
  await expect.element(dialog).toHaveFocus();
  await page.getByRole("button", { name: "Open as tab" }).click();
  expect(activate).toHaveBeenCalledExactlyOnceWith("look");
  await page.getByRole("button", { name: "Close quick look" }).click();
  await userEvent.keyboard("{Escape}");
  expect(close.mock.calls).toEqual([["look"], ["look"]]);
  await screen.unmount();
  expect(document.activeElement).toBe(before);
  before.remove();
});
