import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import PasswordsPage from "../components/sections/PasswordsPage.svelte";

const native = vi.hoisted(() => ({
  preference: vi.fn(),
  vault: vi.fn(),
  private: vi.fn(() => false),
  data: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    passwordManagerPreference: native.preference,
    passwordSettings: native.vault,
    browsingDataCall: native.data,
  });
});
vi.mock("$domain/profiles", () => ({
  profiles: {
    current: () => ({ id: "profile-a", name: "Personal" }),
    inPrivate: native.private,
    retain: vi.fn(),
    release: vi.fn(),
  },
}));

const current = {
  status: "ok",
  data: { at_launch: "webview2", saved: "webview2", restart_required: false },
};

test("a confirmed choice shows the restart reminder until reverted", async () => {
  native.preference
    .mockReset()
    .mockResolvedValueOnce(current)
    .mockResolvedValueOnce({
      status: "ok",
      data: { at_launch: "webview2", saved: "rich", restart_required: true },
    })
    .mockResolvedValueOnce(current);
  const view = await render(PasswordsPage);
  const picker = view.getByRole("button", { name: "Password manager" });
  await picker.click();
  await page.getByRole("option", { name: "Rich Browser" }).click();
  await expect.element(view.getByText("Restart needed")).toBeVisible();
  expect(native.preference).toHaveBeenLastCalledWith("profile-a", {
    expected: "webview2",
    next: "rich",
  });
  await picker.click();
  await page.getByRole("option", { name: "WebView2" }).click();
  await expect.poll(() => native.preference.mock.calls.length).toBe(3);
  await expect.element(view.getByText("Restart needed")).not.toBeInTheDocument();
  await view.unmount();
});

test("refusal requires a fresh read and never reports a successful switch", async () => {
  native.preference
    .mockReset()
    .mockResolvedValueOnce(current)
    .mockResolvedValueOnce({ status: "ok", data: null })
    .mockResolvedValueOnce(current);
  const view = await render(PasswordsPage);
  await view.getByRole("button", { name: "Password manager" }).click();
  await page.getByRole("option", { name: "Rich Browser" }).click();
  await view.getByRole("button", { name: "Try again" }).click();
  expect(native.preference).toHaveBeenLastCalledWith("profile-a", null);
  await expect
    .element(view.getByRole("button", { name: "Password manager" }))
    .toHaveTextContent("WebView2");
  await view.unmount();
});

const rich = {
  status: "ok",
  data: { at_launch: "rich", saved: "rich", restart_required: false },
};
const remove = { name: "Delete old WebView2 passwords" };

test("old passwords can be deleted only while Rich Browser keeps them", async () => {
  native.data.mockReset();
  for (const data of [
    current.data,
    { at_launch: "webview2", saved: "rich", restart_required: true },
  ]) {
    native.preference.mockReset().mockResolvedValue({ status: "ok", data });
    const view = await render(PasswordsPage);
    await expect.element(view.getByRole("button", { name: "Password manager" })).toBeVisible();
    await expect.element(view.getByRole("button", remove)).not.toBeInTheDocument();
    await view.unmount();
  }
  expect(native.data).not.toHaveBeenCalled();
});

test("old passwords go only after a confirmation that starts on Cancel", async () => {
  native.preference.mockReset().mockResolvedValue(rich);
  native.data.mockReset();
  const view = await render(PasswordsPage);
  await view.getByRole("button", remove).click();
  const dialog = page.getByRole("dialog");
  await expect.element(dialog).toHaveTextContent("Personal");
  const cancel = dialog.getByRole("button", { name: "Cancel" });
  await expect.element(cancel).toHaveFocus();
  await cancel.click();
  await expect.element(dialog).not.toBeInTheDocument();
  expect(native.data).not.toHaveBeenCalled();

  let finish!: (answer: { kind: "cleared" }) => void;
  native.data.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  await view.getByRole("button", remove).click();
  await dialog.getByRole("button", { name: "Delete forever" }).click();
  expect(native.data.mock.calls).toEqual([["profile-a", { kind: "old_passwords" }]]);
  const deleted = view.getByText("WebView2 deleted its old passwords", { exact: false });
  await expect.element(deleted).not.toBeInTheDocument();
  finish({ kind: "cleared" });
  await expect.element(deleted).toBeVisible();
  await expect.element(dialog).not.toBeInTheDocument();
  await view.unmount();
});

test("a deletion WebView2 did not confirm never looks done", async () => {
  native.preference.mockReset().mockResolvedValue(rich);
  native.data
    .mockReset()
    .mockResolvedValueOnce({ kind: "error", error: "failed" })
    .mockResolvedValueOnce({ kind: "partly_cleared" })
    .mockRejectedValueOnce(new Error("gone"));
  const view = await render(PasswordsPage);
  await view.getByRole("button", remove).click();
  const dialog = page.getByRole("dialog");
  for (let attempt = 1; attempt <= 3; attempt++) {
    await dialog.getByRole("button", { name: "Delete forever" }).click();
    await expect.poll(() => native.data.mock.calls.length).toBe(attempt);
    await expect.element(dialog.getByRole("alert")).toHaveTextContent("did not confirm");
  }
  expect(document.body.textContent).not.toContain("deleted its old passwords");
  await view.unmount();
});

test("private chrome cannot request a persistent preference", async () => {
  native.preference.mockReset();
  native.vault.mockClear();
  native.private.mockReturnValue(true);
  try {
    const view = await render(PasswordsPage);
    await expect
      .element(view.getByRole("button", { name: "Password manager" }))
      .not.toBeInTheDocument();
    expect(native.preference).not.toHaveBeenCalled();
    expect(native.vault).not.toHaveBeenCalled();
    await view.unmount();
  } finally {
    native.private.mockReturnValue(false);
  }
});
