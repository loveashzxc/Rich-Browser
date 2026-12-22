import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";

import PasswordsPage from "./PasswordSettingsStage.svelte";

import type { VaultSession } from "$features/passwords";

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

test("Rich opens a scoped vault on demand, retries Hello and closes the same scope", async () => {
  native.preference.mockReset().mockResolvedValue({
    status: "ok",
    data: { at_launch: "rich", saved: "rich", restart_required: false },
  });
  const row = {
    id: "opaque",
    origin: "https://fixture.example",
    username: "synthetic",
    note: null,
    weak: false,
    reused: false,
  };
  native.vault
    .mockReset()
    .mockResolvedValueOnce({ status: "ok", data: { kind: "open", scope: "scope-a" } })
    .mockResolvedValueOnce({ status: "ok", data: { kind: "rows", entries: [row] } })
    .mockResolvedValueOnce({ status: "ok", data: null })
    .mockResolvedValueOnce({ status: "ok", data: { kind: "value", value: "test-only" } })
    .mockResolvedValueOnce({ status: "ok", data: { kind: "done" } });
  const view = await render(PasswordsPage);
  const reveal = view.getByRole("button", { name: "Show password" });
  await expect.element(reveal).toBeVisible();
  expect(native.vault.mock.calls).toEqual([
    ["profile-a", null, { kind: "open" }],
    ["profile-a", "scope-a", { kind: "list", health: false }],
  ]);
  await reveal.click();
  await expect.element(view.getByText("Verification cancelled or unavailable")).toBeVisible();
  await reveal.click();
  await expect.element(view.getByText("test-only")).toBeVisible();
  await view.unmount();
  expect(native.vault).toHaveBeenLastCalledWith("profile-a", "scope-a", { kind: "close" });
});

function vaultFixture() {
  const account = { id: "local", origin: "https://fixture.example", username: "person" };
  return {
    profile: "profile-a",
    scope: "generation-1",
    back: "Back to list",
    loading: "Loading vault",
    labels: {
      title: "Accounts",
      summary: "On this device",
      search: "Search",
      saved: "Saved",
      empty: "Empty",
      unavailable: "Not available",
      origin: "Site",
      username: "Username",
      note: "Note",
      password: "Password",
      hidden: "Hidden",
      show: "Verify",
      proving: "Verifying",
      cancelled: "Cancelled",
      protect: "Locked",
      importLabel: "Import CSV",
      health: "Review passwords",
      weak: "Weak",
      reused: "Reused",
    },
    actions: {
      labels: {
        edit: "Edit",
        remove: "Delete",
        confirm: "Delete account?",
        generate: "Generate",
        replacement: "Replacement",
        save: "Save",
        cancel: "Cancel",
        failed: "Failed",
        unchanged: "Keep",
        generated: "Generated",
      },
      update: vi.fn(async () => false),
      remove: vi.fn(async () => false),
      generate: vi.fn(async () => null),
    },
    importLabels: {
      title: "Import",
      select: "Choose",
      cancel: "Cancel",
      importCount: (n: number) => "Import " + n,
      added: "New",
      duplicates: "Skipped",
      badRows: "Invalid",
      privateNote: "Local",
      fileHint: "CSV",
      refused: "Refused",
      unavailable: "Unavailable",
      complete: (n: number) => "Added " + n,
      deleteManually: "Remove CSV manually",
    },
    list: vi.fn(async (_scope: string, health: boolean) => [{ ...account, weak: health }]),
    select: vi.fn(async () => ({
      kind: "preview" as const,
      ticket: "preview-1",
      fileName: "fixture.csv",
      add: 1,
      duplicate: 0,
      invalid: 0,
    })),
    discard: vi.fn(),
    commit: vi.fn(async () => 1),
    reveal: vi.fn(async () => null),
  } satisfies VaultSession;
}

const rich = { status: "ok", data: { at_launch: "rich", saved: "rich", restart_required: false } };

test("a vault is opened only for an active Rich profile, then health and CSV settle explicitly", async () => {
  native.preference.mockReset().mockResolvedValue(rich);
  const vault = vaultFixture();
  const view = await render(PasswordsPage, { vault });
  await expect.element(view.getByRole("button", { name: /person/ })).toBeVisible();
  expect(vault.list.mock.calls).toEqual([["generation-1", false]]);
  await view.getByRole("button", { name: "Review passwords" }).click();
  await expect.element(view.getByText("Weak")).toBeVisible();
  await view.getByRole("button", { name: "Import CSV" }).click();
  await view.getByRole("button", { name: "Choose" }).click();
  await expect.element(view.getByText("fixture.csv")).toBeVisible();
  expect(vault.commit).not.toHaveBeenCalled();
  await view.getByRole("button", { name: "Import 1" }).click();
  await expect.element(view.getByText("Added 1")).toBeVisible();
  expect(vault.commit.mock.calls).toEqual([["generation-1", "preview-1"]]);
  await view.getByRole("button", { name: "Back to list" }).click();
  await expect.poll(() => vault.list.mock.calls.length).toBe(3);
  await view.unmount();
  expect(vault.discard).not.toHaveBeenCalled();
});

test("an open preview is revoked when switching to an unrelated profile scope", async () => {
  native.preference.mockReset().mockResolvedValue(rich);
  const vault = vaultFixture();
  const view = await render(PasswordsPage, { vault });
  await view.getByRole("button", { name: "Import CSV" }).click();
  await view.getByRole("button", { name: "Choose" }).click();
  await expect.element(view.getByText("fixture.csv")).toBeVisible();
  await view.rerender({ vault: { ...vault, profile: "other" } });
  await expect.poll(() => vault.discard.mock.calls).toEqual([["generation-1", "preview-1"]]);
  expect(vault.commit).not.toHaveBeenCalled();
  expect(vault.list).toHaveBeenCalledOnce();
  await view.unmount();
});

test("a saved Rich choice pending restart cannot open a WebView2 session", async () => {
  native.preference.mockReset().mockResolvedValue({
    status: "ok",
    data: { at_launch: "webview2", saved: "rich", restart_required: true },
  });
  const vault = vaultFixture();
  const view = await render(PasswordsPage, { vault });
  await expect.element(view.getByText("Restart needed")).toBeVisible();
  expect(vault.list).not.toHaveBeenCalled();
  await view.unmount();
});
