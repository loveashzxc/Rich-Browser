import { beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { AccountAction, AccountView } from "$shared/ipc/bindings";
import AccountDialogs from "../components/AccountDialogs.svelte";

const call = vi.hoisted(() => vi.fn());
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ accountCall: call });
});
vi.mock("$domain/surface", () => ({ holdChromeModal: () => () => {}, surface: { open: vi.fn() } }));

const view = { available: true, on: true, step: { kind: "idle" } } as AccountView;
const actions = () => call.mock.calls.map(([action]) => action as AccountAction);
const promise = () => page.getByText(/First we save things as they are now/);

beforeEach(() => {
  call.mockReset().mockImplementation(async (action: AccountAction) => ({
    status: "ok",
    data:
      action.kind === "copies"
        ? {
            kind: "copies",
            copies: [{ file: "a", computer: "DESKTOP", taken: 1_700_000_000, here: true }],
          }
        : action.kind === "read"
          ? { kind: "summary", holds: {}, counts: {} }
          : action.kind === "restore" && action.save_first
            ? { kind: "save_failed", trouble: "full" }
            : { kind: "restored", counts: {}, extensions: [], partial: false },
  }));
});

test("the promise to save first is gone once saving has failed", async () => {
  await render(AccountDialogs, { view, question: "pick", onchanged: vi.fn() });
  await expect.element(promise()).toBeVisible();
  expect(page.getByRole("button", { name: "Restore without saving" }).query()).toBeNull();

  await page.getByRole("button", { name: "Restore", exact: true }).click();

  const alert = page.getByRole("alert");
  await expect.element(alert).toHaveTextContent("What is here now could not be saved first.");
  await expect.element(alert).toHaveTextContent("The copy did not fit.");
  expect(alert.element().querySelector("svg")).not.toBeNull();
  expect(promise().query()).toBeNull();
  await expect
    .element(page.getByText("Tabs and settings become as they are in the copy."))
    .toBeVisible();
  expect(actions().at(-1)).toMatchObject({ kind: "restore", save_first: true });
});

test("after a failure saving again and going without are separate buttons", async () => {
  await render(AccountDialogs, { view, question: "pick", onchanged: vi.fn() });
  await page.getByRole("button", { name: "Restore", exact: true }).click();

  const again = page.getByRole("button", { name: "Save and restore", exact: true });
  const without = page.getByRole("button", { name: "Restore without saving" });
  await expect.element(without).toHaveAttribute("data-variant", "ghost");
  // Its own row, under the main one.
  expect(without.element().getBoundingClientRect().top).toBeGreaterThanOrEqual(
    again.element().getBoundingClientRect().bottom,
  );

  await again.click();
  await expect.poll(() => actions().filter((action) => action.kind === "restore").length).toBe(2);
  expect(actions().at(-1)).toMatchObject({ save_first: true });

  await without.click();
  await expect.poll(() => actions().at(-1)).toMatchObject({ save_first: false });
});

test("going without saving never brings the promise to save back", async () => {
  await render(AccountDialogs, { view, question: "pick", onchanged: vi.fn() });
  await page.getByRole("button", { name: "Restore", exact: true }).click();
  const without = page.getByRole("button", { name: "Restore without saving" });
  await expect.element(without).toBeVisible();

  // The answer never comes: what the dialog says while it works is what counts.
  call.mockReturnValue(new Promise(() => {}));
  await without.click();

  await expect.element(page.getByRole("status")).toBeVisible();
  expect(promise().query()).toBeNull();
  await expect.element(without).toHaveAttribute("aria-busy", "true");
});

test("a narrow window wraps the answers and clips none", async () => {
  const before = { width: window.innerWidth, height: window.innerHeight };
  await page.viewport(280, 700);
  try {
    await render(AccountDialogs, { view, question: "pick", onchanged: vi.fn() });
    await page.getByRole("button", { name: "Restore", exact: true }).click();
    await expect.element(page.getByRole("alert")).toBeVisible();
    const dialog = document.querySelector("dialog")!;
    const frame = dialog.getBoundingClientRect();
    expect(dialog.scrollWidth).toBeLessThanOrEqual(dialog.clientWidth);
    for (const button of dialog.querySelectorAll("button")) {
      const box = button.getBoundingClientRect();
      expect(box.left).toBeGreaterThanOrEqual(frame.left);
      expect(box.right).toBeLessThanOrEqual(frame.right);
    }
  } finally {
    await page.viewport(before.width, before.height);
  }
});
