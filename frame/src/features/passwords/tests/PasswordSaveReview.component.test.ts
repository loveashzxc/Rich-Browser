import { expect, test, vi } from "vitest";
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
