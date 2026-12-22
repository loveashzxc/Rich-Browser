import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import PasswordsPage from "../components/sections/PasswordsPage.svelte";

const native = vi.hoisted(() => ({
  preference: vi.fn(),
  vault: vi.fn(),
  private: vi.fn(() => false),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    passwordManagerPreference: native.preference,
    passwordSettings: native.vault,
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
