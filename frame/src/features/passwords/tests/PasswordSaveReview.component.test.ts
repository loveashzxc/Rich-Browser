import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import PasswordSaveReview from "../components/PasswordSaveReview.svelte";

const labels = {
  saveTitle: "Save password?",
  updateTitle: "Update password?",
  save: "Save",
  update: "Update",
  cancel: "Not now",
  account: "Choose an account to update",
  local: "This decision stays on this device.",
};

test("a create review only approves the exact pending action after explicit save", async () => {
  const confirm = vi.fn();
  const view = await render(PasswordSaveReview, {
    labels,
    review: {
      kind: "save",
      ticket: "review-a",
      origin: "https://atlas.example",
      username: "test@atlas.example",
    },
    onconfirm: confirm,
    oncancel: vi.fn(),
  });
  await expect.element(view.getByRole("dialog", { name: labels.saveTitle })).toBeVisible();
  expect(confirm).not.toHaveBeenCalled();
  await view.getByRole("button", { name: labels.save, exact: true }).click();
  expect(confirm.mock.calls).toEqual([["review-a", null]]);
  await expect.element(view.getByRole("button", { name: labels.save, exact: true })).toBeDisabled();
});

test("an update requires a specific eligible account and never chooses for the user", async () => {
  const confirm = vi.fn();
  const cancel = vi.fn();
  const view = await render(PasswordSaveReview, {
    labels,
    review: {
      kind: "update",
      ticket: "review-b",
      origin: "https://atlas.example",
      accounts: [
        { id: "one", username: "one@atlas.example" },
        { id: "two", username: "two@atlas.example" },
      ],
    },
    onconfirm: confirm,
    oncancel: cancel,
  });
  const button = view.getByRole("button", { name: labels.update, exact: true });
  await expect.element(button).toBeDisabled();
  await view.getByRole("radio", { name: "two@atlas.example" }).click();
  await button.click();
  expect(confirm.mock.calls).toEqual([["review-b", "two"]]);
  expect(cancel).not.toHaveBeenCalled();
});

for (const mode of ["dark", "light"] as const) {
  test(`review fits long logins and reduced motion in ${mode}`, async () => {
    const root = document.documentElement;
    const before = [root.dataset.theme, root.dataset.reduceMotion];
    root.dataset.theme = mode;
    root.dataset.reduceMotion = "true";
    try {
      await page.viewport(360, 390);
      const view = await render(PasswordSaveReview, {
        labels,
        review: {
          kind: "update",
          ticket: "choice",
          origin: "https://atlas.example",
          accounts: [
            { id: "a", username: "personal@atlas.example" },
            { id: "b", username: "work@atlas.example" },
          ],
        },
        onconfirm: vi.fn(),
        oncancel: vi.fn(),
      });
      const dialog = view.getByRole("dialog").element();
      await view.getByRole("radio", { name: "work@atlas.example" }).click();
      expect(parseFloat(getComputedStyle(dialog).animationDuration)).toBeLessThan(0.001);
      expect(dialog.scrollWidth).toBeLessThanOrEqual(dialog.clientWidth);
      await page.screenshot({ path: `../../../../../target/look/passwords/review-${mode}.png` });
      await view.rerender({
        labels,
        review: {
          kind: "save",
          ticket: "long",
          origin: "https://atlas.example",
          username: "x".repeat(200),
        },
        onconfirm: vi.fn(),
        oncancel: vi.fn(),
      });
      expect(dialog.scrollWidth).toBeLessThanOrEqual(dialog.clientWidth);
    } finally {
      if (before[0]) root.dataset.theme = before[0];
      else delete root.dataset.theme;
      if (before[1]) root.dataset.reduceMotion = before[1];
      else delete root.dataset.reduceMotion;
      await page.viewport(900, 600);
    }
  });
}

test("declining never confirms the pending action", async () => {
  const confirm = vi.fn();
  const cancel = vi.fn();
  const view = await render(PasswordSaveReview, {
    labels,
    review: {
      kind: "save",
      ticket: "review-c",
      origin: "https://atlas.example",
      username: "demo@atlas.example",
    },
    onconfirm: confirm,
    oncancel: cancel,
  });
  await view.getByRole("button", { name: labels.cancel }).click();
  expect(cancel).toHaveBeenCalledOnce();
  expect(confirm).not.toHaveBeenCalled();
});
