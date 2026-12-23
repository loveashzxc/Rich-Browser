import { expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import PasswordVaultSettingsPreview from "../components/PasswordVaultSettingsPreview.svelte";
import PasswordVault from "../components/PasswordVault.svelte";

const labels = {
  title: "Passwords",
  summary: "Stored on this device, separately for each profile.",
  search: "Search site, username or note",
  saved: "Saved accounts",
  empty: "No matching accounts.",
  unavailable: "The local password manager is unavailable.",
  origin: "Site",
  username: "Username",
  note: "Note",
  password: "Password",
  hidden: "Password hidden",
  show: "Request Windows Hello",
  proving: "Waiting for Windows Hello",
  cancelled: "Windows Hello was cancelled. Password stays hidden.",
  away: "Not shown: the window is not active.",
  protect: "A password is shown only after Windows Hello.",
  copyName: "Copy username",
  copied: "Copied",
  copyPassword: "Copy password",
  add: "Add",
  generator: "Generator",
  importLabel: "Import CSV",
  exportLabel: "Export CSV",
  health: "Check passwords",
  weak: "Weak",
  reused: "Reused",
};

const entries = [
  {
    id: "work",
    origin: "https://atlas.example",
    username: "work@atlas.example",
    note: "Team workspace",
    reused: true,
  },
  {
    id: "other",
    origin: "https://folio.example",
    username: "demo@folio.example",
    note: "Personal",
    weak: true,
  },
];

test("a reveal is tied to one selected account and is dismissed before another can be shown", async () => {
  const hide = vi.fn();
  const props = { labels, status: "available" as const, entries, ...actions(), onhide: hide };
  const view = await render(PasswordVaultSettingsPreview, {
    ...props,
    revealed: { id: "work", value: "synthetic-marker" },
  });
  await expect.element(view.getByText("synthetic-marker")).toBeVisible();
  await view.getByRole("button", { name: /demo@folio.example/ }).click();
  expect(hide).toHaveBeenCalledOnce();
  expect(view.getByText("synthetic-marker").query()).toBeNull();
  await view.rerender({ ...props, revealed: { id: "work", value: "late-response" } });
  expect(view.getByText("late-response").query()).toBeNull();
  await view.unmount();
});

test("a late verification cannot reveal a previously selected account after returning to it", async () => {
  let finish!: (answer: { value: string }) => void;
  const response = new Promise<{ value: string }>((resolve) => {
    finish = resolve;
  });
  const reveal = vi.fn(() => response);
  const view = await render(PasswordVault, {
    labels,
    status: "available",
    scope: "fixture-1",
    entries,
    reveal,
    ...requests(),
  });
  await view.getByRole("button", { name: labels.show }).click();
  await expect.element(view.getByText(labels.proving)).toBeVisible();
  expect(reveal).toHaveBeenCalledWith("fixture-1", "work");
  await view.getByRole("button", { name: /demo@folio.example/ }).click();
  await view.getByRole("button", { name: /work@atlas.example/ }).click();
  finish({ value: "late-marker" });
  await new Promise((resolve) => requestAnimationFrame(resolve));
  expect(view.getByText("late-marker").query()).toBeNull();
  await expect.element(view.getByLabelText(labels.hidden)).toBeVisible();
  await view.unmount();
});

/** A vault whose Windows Hello has answered, in a page with this focus. */
async function answered(focused: () => boolean) {
  const focus = vi.spyOn(document, "hasFocus").mockImplementation(focused);
  const view = await render(PasswordVault, {
    labels,
    status: "available",
    scope: "fixture-1",
    entries,
    reveal: vi.fn(async () => ({ value: "synthetic-marker" })),
    ...requests(),
  });
  await view.getByRole("button", { name: labels.show }).click();
  return { view, focus, secret: view.getByText("synthetic-marker") };
}

test("a password waits for the keyboard to come back and stay", async () => {
  let focused = false;
  const { view, focus, secret } = await answered(() => focused);
  await vi.waitFor(() => expect(focus).toHaveBeenCalled());
  expect(secret.query()).toBeNull();
  // One passing moment of focus is not a return.
  focus.mockImplementationOnce(() => true);
  const calls = focus.mock.calls.length;
  await vi.waitFor(() => expect(focus.mock.calls.length).toBeGreaterThan(calls + 2));
  expect(secret.query()).toBeNull();
  focused = true;
  await expect.element(secret).toBeVisible();
  focus.mockRestore();
  await view.unmount();
});

test("a password that cannot be shown says so", async () => {
  const { view, focus, secret } = await answered(() => false);
  await expect.element(view.getByText(labels.away), { timeout: 3000 }).toBeVisible();
  expect(secret.query()).toBeNull();
  await expect.element(view.getByLabelText(labels.hidden)).toBeVisible();
  await expect.element(view.getByRole("button", { name: labels.show })).toBeEnabled();
  focus.mockRestore();
  await view.unmount();
});

test("leaving the window hides a shown password at once", async () => {
  const { view, focus, secret } = await answered(() => true);
  await expect.element(secret).toBeVisible();
  window.dispatchEvent(new Event("blur"));
  await expect.element(view.getByLabelText(labels.hidden)).toBeVisible();
  expect(secret.query()).toBeNull();
  focus.mockRestore();
  await view.unmount();
});

function editorActions() {
  return {
    labels: {
      edit: "Edit",
      remove: "Delete",
      confirm: "Delete this account?",
      generate: "Generate password",
      replacement: "New password",
      save: "Save",
      cancel: "Cancel",
      failed: "Not saved",
      unchanged: "Leave blank to keep",
      generated: "Password generated",
    },
    generate: vi.fn(async (): Promise<string | null> => "synthetic-generated-marker"),
    update: vi.fn(async () => null),
    remove: vi.fn(async () => "Not saved"),
  };
}

test("edit waits for confirmation and keeps generated values out of the list", async () => {
  const editor = editorActions();
  const view = await render(PasswordVault, {
    labels,
    status: "available",
    scope: "s1",
    entries,
    actions: editor,
    reveal: vi.fn(),
    ...requests(),
  });
  await view.getByRole("button", { name: "Edit" }).click();
  const note = view.getByRole("textbox", { name: labels.note });
  await expect.element(note).toHaveFocus();
  await expect.element(view.getByRole("button", { name: "Save", exact: true })).toBeDisabled();
  await note.fill("New note");
  await view.getByRole("button", { name: "Generate password" }).click();
  await expect.element(view.getByText("Password generated")).toBeVisible();
  expect(document.body.textContent).not.toContain("synthetic-generated-marker");
  expect(editor.update).not.toHaveBeenCalled();
  await view.getByRole("button", { name: "Save", exact: true }).click();
  expect(editor.update.mock.calls).toEqual([
    ["s1", "work", "New note", "synthetic-generated-marker"],
  ]);
  await expect.element(view.getByRole("button", { name: "Edit" })).toHaveFocus();
});

test("delete requires the exact account, allows Escape and reports native refusal", async () => {
  const editor = editorActions();
  const view = await render(PasswordVault, {
    labels,
    status: "available",
    scope: "s1",
    entries,
    actions: editor,
    reveal: vi.fn(),
    ...requests(),
  });
  const remove = view.getByRole("button", { name: "Delete", exact: true });
  await remove.click();
  await expect.element(view.getByRole("button", { name: "Cancel" })).toHaveFocus();
  await expect.element(view.getByText("Delete this account?")).toBeVisible();
  await userEvent.keyboard("{Escape}");
  expect(editor.remove).not.toHaveBeenCalled();
  await expect.element(remove).toHaveFocus();
  await remove.click();
  await remove.click();
  expect(editor.remove.mock.calls).toEqual([["s1", "work"]]);
  await expect.element(view.getByRole("alert")).toHaveTextContent("Not saved");
  await expect.element(view.getByRole("button", { name: /work@atlas.example/ })).toBeVisible();
});

test("switching records discards a late generator response", async () => {
  const editor = editorActions();
  let resolve!: (value: string) => void;
  editor.generate.mockImplementationOnce(
    () =>
      new Promise<string>((done) => {
        resolve = done;
      }),
  );
  const view = await render(PasswordVault, {
    labels,
    status: "available",
    scope: "s1",
    entries,
    actions: editor,
    reveal: vi.fn(),
    ...requests(),
  });
  await view.getByRole("button", { name: "Edit" }).click();
  await view.getByRole("button", { name: "Generate password" }).click();
  await view.getByRole("button", { name: /demo@folio.example/ }).click();
  resolve("discard-me");
  await view.getByRole("button", { name: "Edit" }).click();
  await expect.element(view.getByLabelText("New password")).toHaveValue("");
  expect(editor.update).not.toHaveBeenCalled();
});

for (const mode of ["dark", "light"] as const) {
  test(`vault editor in ${mode} fits within the settings page`, async () => {
    const root = document.documentElement;
    const before = root.dataset.theme;
    root.dataset.theme = mode;
    try {
      await page.viewport(780, 720);
      const view = await render(PasswordVault, {
        labels,
        status: "available",
        scope: "s1",
        entries,
        actions: editorActions(),
        reveal: vi.fn(),
        ...requests(),
      });
      await view.getByRole("button", { name: "Edit" }).click();
      await new Promise((resolve) => setTimeout(resolve, 300));
      expect(root.scrollWidth).toBeLessThanOrEqual(root.clientWidth);
      await page.screenshot({ path: `../../../../../target/look/passwords/editor-${mode}.png` });
    } finally {
      if (before) root.dataset.theme = before;
      else delete root.dataset.theme;
      await page.viewport(900, 600);
    }
  });
}

function actions() {
  return {
    onreveal: vi.fn(),
    oncopyname: vi.fn(),
    oncopy: vi.fn(),
    onadd: vi.fn(),
    ongenerate: vi.fn(),
    onimport: vi.fn(),
    onhealth: vi.fn(),
  };
}

/** The same for the vault around it. */
function requests() {
  return {
    oncopyname: vi.fn(async () => true),
    oncopy: vi.fn(async () => ({ value: "Leaves in 45 seconds" })),
    onadd: vi.fn(),
    ongenerate: vi.fn(),
    onimport: vi.fn(),
    onhealth: vi.fn(),
  };
}

test("a copied password is never shown, and a refusal says why", async () => {
  const copy = vi
    .fn<(scope: string, id: string) => Promise<{ value: string } | { refused: string }>>()
    .mockResolvedValueOnce({ refused: "Hello did not know you" })
    .mockResolvedValueOnce({ value: "Leaves in 45 seconds" });
  const props = { ...requests(), oncopy: copy };
  const view = await render(PasswordVault, {
    labels,
    status: "available",
    scope: "s1",
    entries,
    reveal: vi.fn(),
    ...props,
  });
  await view.getByRole("button", { name: labels.copyPassword }).click();
  await expect.element(view.getByText("Hello did not know you")).toBeVisible();
  await view.getByRole("button", { name: labels.copyPassword }).click();
  await expect.element(view.getByText("Leaves in 45 seconds")).toBeVisible();
  expect(copy.mock.calls).toEqual([
    ["s1", "work"],
    ["s1", "work"],
  ]);
  await expect.element(view.getByLabelText(labels.hidden)).toBeVisible();
  await view.getByRole("button", { name: labels.copyName }).click();
  expect(props.oncopyname).toHaveBeenCalledWith("work@atlas.example");
  await expect.element(view.getByText("Copied", { exact: true })).toBeVisible();
});

test("Ctrl K reaches the search and rows name the site", async () => {
  const view = await render(PasswordVaultSettingsPreview, {
    labels,
    status: "available",
    entries,
    ...actions(),
  });
  await expect
    .element(view.getByRole("button", { name: /^F folio\.example demo@/ }))
    .not.toBeInTheDocument();
  await expect.element(view.getByRole("button", { name: /^folio\.example/ })).toBeVisible();
  await userEvent.keyboard("{Control>}k{/Control}");
  await expect.element(view.getByRole("searchbox", { name: labels.search })).toHaveFocus();
  try {
    await page.viewport(420, 760);
    await expect
      .poll(() => view.container.scrollWidth - view.container.clientWidth)
      .toBeLessThanOrEqual(0);
    await page.screenshot({ path: "../../../../../target/look/passwords/vault-narrow.png" });
  } finally {
    await page.viewport(900, 600);
  }
});

test("filters and shows only display metadata by site, login or note", async () => {
  const view = await render(PasswordVaultSettingsPreview, {
    labels,
    status: "available",
    entries,
    verification: "locked",
    ...actions(),
  });
  const search = view.getByRole("searchbox", { name: labels.search });
  await search.fill("workspace");
  await expect.element(view.getByRole("button", { name: /work@atlas.example/ })).toBeVisible();
  expect(view.getByRole("button", { name: /demo@folio.example/ }).query()).toBeNull();
  await expect.element(view.getByLabelText(labels.hidden)).toBeVisible();
  await search.fill("folio.example");
  await expect.element(view.getByRole("button", { name: /demo@folio.example/ })).toBeVisible();
  await search.fill("no-result");
  await expect.element(view.getByText(labels.empty)).toBeVisible();
});

test("requests verification only for the selected row and keeps the value hidden on cancellation", async () => {
  const events = actions();
  const view = await render(PasswordVaultSettingsPreview, {
    labels,
    status: "available",
    entries,
    verification: "locked",
    ...events,
  });
  expect(events.onreveal).not.toHaveBeenCalled();
  await view.getByRole("button", { name: /demo@folio.example/ }).click();
  await view.getByRole("button", { name: labels.show }).click();
  expect(events.onreveal.mock.calls).toEqual([["other"]]);
  await view.rerender({
    labels,
    status: "available",
    entries,
    verification: "cancelled",
    ...events,
  });
  await expect.element(view.getByText(labels.cancelled)).toBeVisible();
  await expect.element(view.getByLabelText(labels.hidden)).toBeVisible();
});

test("an unavailable scope hides existing metadata and does not offer verification", async () => {
  const events = actions();
  const view = await render(PasswordVaultSettingsPreview, {
    labels,
    status: "unavailable",
    entries,
    verification: "locked",
    ...events,
  });
  await expect.element(view.getByText(labels.unavailable)).toBeVisible();
  expect(view.getByRole("button", { name: /work@atlas.example/ }).query()).toBeNull();
  expect(view.getByRole("button", { name: labels.show }).query()).toBeNull();
  expect(events.onreveal).not.toHaveBeenCalled();
});
