import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";

import PasswordsPage from "./PasswordSettingsStage.svelte";

import type { VaultSession } from "$features/passwords";

const native = vi.hoisted(() => ({
  vault: vi.fn(),
  private: vi.fn(() => false),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    oldPasswords: async () => ({ status: "ok", data: "none" }),
    passwordSettings: native.vault,
    chromeModal: async () => {},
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
    .mockResolvedValueOnce({ status: "ok", data: { kind: "refused", reason: "cancelled" } })
    .mockResolvedValueOnce({ status: "ok", data: { kind: "value", value: "test-only" } })
    .mockResolvedValueOnce({ status: "ok", data: { kind: "done" } });
  const view = await render(PasswordsPage);
  await page.screenshot({ path: "../../../../../target/look/passwords/vault-export.png" });
  const reveal = view.getByRole("button", { name: "Show password" });
  await expect.element(reveal).toBeVisible();
  expect(native.vault.mock.calls).toEqual([
    ["profile-a", null, { kind: "open" }],
    ["profile-a", "scope-a", { kind: "list", health: false }],
  ]);
  await reveal.click();
  await expect
    .element(view.getByText("Windows Hello was cancelled. Nothing changed."))
    .toBeVisible();
  await reveal.click();
  await expect.element(view.getByText("test-only")).toBeVisible();
  await view.unmount();
  expect(native.vault).toHaveBeenLastCalledWith("profile-a", "scope-a", { kind: "close" });
});

test("native exports and previews in words, with numbers and no file name of its own", async () => {
  const row = { id: "a", origin: "https://a.example", username: "b", note: null };
  const say = (data: unknown) => ({ status: "ok", data });
  native.vault
    .mockReset()
    .mockResolvedValueOnce(say({ kind: "open", scope: "scope-a" }))
    .mockResolvedValueOnce(say({ kind: "rows", entries: [{ ...row, weak: false, reused: false }] }))
    .mockResolvedValueOnce(say({ kind: "exported", count: 12 }))
    .mockResolvedValueOnce(say({ kind: "refused", reason: "not_written" }))
    .mockResolvedValueOnce(
      say({ kind: "preview", ticket: "t", name: "p.csv", add: 3, duplicate: 2, invalid: 1 }),
    )
    .mockResolvedValue(say({ kind: "done" }));
  const view = await render(PasswordsPage);
  const confirm = async () => {
    await view.getByRole("button", { name: "Export CSV" }).click();
    const warning = page.getByRole("dialog", { name: "Export passwords?" });
    await expect.element(warning).toHaveTextContent("“Personal” as plain text");
    await warning.getByRole("button", { name: "Choose where to save" }).click();
  };
  await confirm();
  await expect.element(view.getByText("Passwords written to the file: 12.")).toBeVisible();
  await page.screenshot({ path: "../../../../../target/look/passwords/exported.png" });
  await confirm();
  await expect.element(view.getByRole("alert")).toHaveTextContent("The file was not written.");
  expect(native.vault.mock.calls.slice(2)).toEqual([
    ["profile-a", "scope-a", { kind: "export" }],
    ["profile-a", "scope-a", { kind: "export" }],
  ]);
  await view.getByRole("button", { name: "Import CSV" }).click();
  await view.getByRole("button", { name: "Choose CSV" }).click();
  await expect.element(view.getByRole("list")).toHaveTextContent(/3 ?Will be added/u);
  await expect.element(view.getByRole("list")).toHaveTextContent(/2 ?Already saved/u);
  await expect.element(view.getByRole("list")).toHaveTextContent(/1 ?Skipped: not an https site/u);
  await page.screenshot({ path: "../../../../../target/look/passwords/import.png" });
  await view.unmount();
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
      away: "Not in front",
      protect: "Locked",
      copyName: "Copy username",
      copied: "Copied",
      copyPassword: "Copy password",
      add: "Add",
      generator: "Generator",
      importLabel: "Import CSV",
      exportLabel: "Export CSV",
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
      update: vi.fn(async () => "Refused"),
      remove: vi.fn(async () => "Refused"),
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
    exportLabels: {
      title: "Export everything?",
      body: "Anyone with the file can read it.",
      confirm: "Choose a place",
      cancel: "Cancel",
    },
    save: vi.fn(async (): Promise<{ value: string } | { refused: string } | null> => null),
    commit: vi.fn(async () => 1),
    reveal: vi.fn(async () => ({ refused: "Refused" })),
    copy: vi.fn(async () => ({ refused: "Refused" })),
    copyName: vi.fn(async () => true),
    add: vi.fn(async (_login: { site: string }): Promise<string | null> => null),
    generate: vi.fn(async (): Promise<string | null> => "synthetic-generated"),
    copyNew: vi.fn(async () => ({ value: "Leaves soon" })),
    addLabels: {
      title: "New login",
      site: "Site",
      username: "Username",
      password: "Password",
      note: "Note",
      generate: "Generate",
      generated: "Generated",
      save: "Save",
      cancel: "Cancel",
      failed: "Failed",
    },
    generatorLabels: {
      title: "New password",
      another: "Another",
      copy: "Copy",
      failed: "Failed",
    },
  } satisfies VaultSession;
}

test("the vault opens for the ordinary profile at once, then health and CSV settle explicitly", async () => {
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

test("a login is added by hand, and a refusal keeps what was typed", async () => {
  const vault = vaultFixture();
  vault.add.mockResolvedValueOnce("Already saved");
  const view = await render(PasswordsPage, { vault });
  await view.getByRole("button", { name: "Add", exact: true }).click();
  const form = view.getByRole("form", { name: "New login" });
  await expect.element(form.getByLabelText("Site")).toHaveFocus();
  const save = form.getByRole("button", { name: "Save" });
  await expect.element(save).toBeDisabled();
  await form.getByLabelText("Site").fill(" atlas.example ");
  await form.getByLabelText("Username").fill("person");
  await form.getByRole("button", { name: "Generate" }).click();
  await expect.element(form.getByText("Generated", { exact: true })).toBeVisible();
  expect(document.body.textContent).not.toContain("synthetic-generated");
  await page.screenshot({ path: "../../../../../target/look/passwords/add.png" });
  await save.click();
  await expect.element(form.getByRole("alert")).toHaveTextContent("Already saved");
  await expect.element(form.getByLabelText("Username")).toHaveValue("person");
  await save.click();
  await expect.poll(() => form.query()).toBeNull();
  const login = {
    site: "atlas.example",
    username: "person",
    password: "synthetic-generated",
    note: "",
  };
  expect(vault.add.mock.calls).toEqual([[login], [login]]);
  await expect.poll(() => vault.list.mock.calls.length).toBe(2);
  await view.unmount();
});

test("the generator offers another password and copies through native", async () => {
  const vault = vaultFixture();
  vault.generate.mockResolvedValueOnce("first-synthetic");
  const view = await render(PasswordsPage, { vault });
  await view.getByRole("button", { name: "Generator" }).click();
  await expect.element(view.getByText("first-synthetic")).toBeVisible();
  await view.getByRole("button", { name: "Another" }).click();
  await expect.element(view.getByText("synthetic-generated")).toBeVisible();
  await view.getByRole("button", { name: "Copy", exact: true }).click();
  await expect.element(view.getByText("Leaves soon")).toBeVisible();
  await page.screenshot({ path: "../../../../../target/look/passwords/generator.png" });
  expect(vault.copyNew.mock.calls).toEqual([["synthetic-generated"]]);
  await view.unmount();
});

test("an export starts only past a warning that begins on Cancel", async () => {
  const vault = vaultFixture();
  const view = await render(PasswordsPage, { vault });
  const start = view.getByRole("button", { name: "Export CSV" });
  const warning = page.getByRole("dialog", { name: "Export everything?" });
  await start.click();
  await expect.element(warning).toHaveTextContent("Anyone with the file can read it.");
  await expect.element(warning.getByRole("button", { name: "Cancel" })).toHaveFocus();
  await page.screenshot({ path: "../../../../../target/look/passwords/export.png" });
  await warning.getByRole("button", { name: "Cancel" }).click();
  await expect.element(warning).not.toBeInTheDocument();
  await start.click();
  await userEvent.keyboard("{Escape}");
  await expect.element(warning).not.toBeInTheDocument();
  expect(vault.save).not.toHaveBeenCalled();

  // No place chosen, a refusal, then a file that is there only once native says so.
  let finish!: (answer: { value: string }) => void;
  vault.save
    .mockResolvedValueOnce(null)
    .mockResolvedValueOnce({ refused: "Not written" })
    .mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  const confirm = async () => {
    await start.click();
    await warning.getByRole("button", { name: "Choose a place" }).click();
    await expect.element(warning).not.toBeInTheDocument();
  };
  await confirm();
  await expect.element(view.getByRole("alert")).not.toBeInTheDocument();
  await confirm();
  await expect.element(view.getByRole("alert")).toHaveTextContent("Not written");
  await confirm();
  await expect.element(start).toBeDisabled();
  await expect.element(view.getByRole("alert")).not.toBeInTheDocument();
  await expect.element(view.getByText("5 written")).not.toBeInTheDocument();
  finish({ value: "5 written" });
  await expect.element(view.getByText("5 written")).toBeVisible();
  await expect.element(start).toBeEnabled();
  expect(vault.save.mock.calls).toEqual([["generation-1"], ["generation-1"], ["generation-1"]]);
  await view.unmount();
});

test("an empty vault has nothing to export", async () => {
  const vault = { ...vaultFixture(), list: vi.fn(async () => []) };
  const view = await render(PasswordsPage, { vault });
  await expect.element(view.getByRole("button", { name: "Export CSV" })).toBeDisabled();
  await view.unmount();
});

test("an open preview is revoked when switching to an unrelated profile scope", async () => {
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
