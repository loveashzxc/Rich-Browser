import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import OldPasswordsQuestion from "../components/OldPasswordsQuestion.svelte";
import PasswordsPage from "../components/sections/PasswordsPage.svelte";

const native = vi.hoisted(() => ({
  old: vi.fn(),
  private: vi.fn(() => false),
  data: vi.fn(),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    oldPasswords: native.old,
    chromeModal: async () => {},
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

const said = (data: "none" | "ask" | "kept" | null) => ({ status: "ok", data });
const remove = { name: "Delete old WebView2 passwords" };

test("the offer to delete old passwords stays until WebView2 deleted them", async () => {
  native.data.mockReset();
  for (const [known, offered] of [
    ["none", false],
    ["ask", true],
    ["kept", true],
    [null, true],
  ] as const) {
    native.old.mockReset().mockResolvedValue(said(known));
    const view = await render(PasswordsPage);
    await expect.poll(() => native.old.mock.calls).toEqual([["profile-a", false]]);
    if (offered) await expect.element(view.getByRole("button", remove)).toBeVisible();
    else await expect.element(view.getByRole("button", remove)).not.toBeInTheDocument();
    // Nobody chooses who keeps the passwords any more.
    expect(view.container.querySelector("[aria-haspopup=listbox]")).toBeNull();
    await view.unmount();
  }
  expect(native.data).not.toHaveBeenCalled();
});

test("old passwords go only after a confirmation that starts on Cancel", async () => {
  native.old.mockReset().mockResolvedValue(said("kept"));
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
  await expect.element(view.getByRole("button", remove)).not.toBeInTheDocument();
  await view.unmount();
});

test("a deletion WebView2 did not confirm never looks done", async () => {
  native.old.mockReset().mockResolvedValue(said("kept"));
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

function question() {
  native.old.mockReset().mockResolvedValue(said("kept"));
  native.data.mockReset();
  return render(OldPasswordsQuestion, { profile: "profile-a", name: "Personal" });
}

test("closing the question in any way means later, and deletes nothing", async () => {
  for (const close of [
    () => page.getByRole("dialog").getByRole("button", { name: "Later" }).click(),
    () => userEvent.keyboard("{Escape}"),
  ]) {
    const view = await question();
    const dialog = page.getByRole("dialog");
    await expect.element(dialog.getByRole("button", { name: "Later" })).toHaveFocus();
    await expect.element(dialog).toHaveTextContent("cannot move them");
    expect(native.old).not.toHaveBeenCalled();
    await close();
    await expect.element(dialog).not.toBeInTheDocument();
    expect(native.old.mock.calls).toEqual([["profile-a", true]]);
    expect(native.data).not.toHaveBeenCalled();
    await view.unmount();
  }
});

test("deleting from the question asks once more, on Cancel", async () => {
  const view = await question();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "Delete now" }).click();
  await expect.element(dialog).toHaveTextContent("deleted forever");
  await expect.element(dialog.getByRole("button", { name: "Cancel" })).toHaveFocus();
  expect(native.old.mock.calls).toEqual([["profile-a", true]]);
  expect(native.data).not.toHaveBeenCalled();
  native.data.mockResolvedValueOnce({ kind: "cleared" });
  await dialog.getByRole("button", { name: "Delete forever" }).click();
  await expect.element(dialog).not.toBeInTheDocument();
  expect(native.data.mock.calls).toEqual([["profile-a", { kind: "old_passwords" }]]);
  await view.unmount();
});

test("private chrome asks about no profile's old passwords", async () => {
  native.old.mockReset();
  native.private.mockReturnValue(true);
  try {
    const view = await render(PasswordsPage);
    await expect.element(view.getByRole("status")).toBeVisible();
    await expect.element(view.getByRole("button")).not.toBeInTheDocument();
    expect(native.old).not.toHaveBeenCalled();
    await view.unmount();
  } finally {
    native.private.mockReturnValue(false);
  }
});
