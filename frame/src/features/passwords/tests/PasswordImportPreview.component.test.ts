import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import PasswordImportPreview from "../components/PasswordImportPreview.svelte";

const labels = {
  title: "Import CSV",
  select: "Choose CSV",
  cancel: "Cancel",
  importCount: (count: number) => "Import " + count,
  added: "to add",
  duplicates: "duplicates skipped",
  badRows: "invalid rows",
  privateNote: "Passwords are never shown in the preview.",
  fileHint: "Only the file you choose, never another browser's store.",
  refused: "This CSV could not be read. Nothing was imported.",
  unavailable: "CSV import is not available here.",
  complete: (count: number) => "Imported " + count,
  deleteManually: "Delete your exported CSV manually when you are done.",
};

const fixture = {
  kind: "preview" as const,
  fileName: "synthetic.csv",
  ticket: "preview-1",
  add: 2,
  duplicate: 1,
  invalid: 3,
};

function actions() {
  return { onselect: vi.fn(), oncancel: vi.fn(), oncommit: vi.fn() };
}

test("shows counts and sends only the opaque ticket on explicit confirmation", async () => {
  const events = actions();
  const view = await render(PasswordImportPreview, { labels, state: fixture, ...events });
  await expect.element(view.getByText("synthetic.csv")).toBeVisible();
  await expect.element(view.getByText(labels.privateNote)).toBeVisible();
  const counts = view.getByRole("list");
  await expect.element(counts).toHaveTextContent("2");
  await expect.element(counts).toHaveTextContent("1");
  await expect.element(counts).toHaveTextContent("3");
  expect(events.oncommit).not.toHaveBeenCalled();
  await view.getByRole("button", { name: "Import 2" }).click();
  expect(events.oncommit.mock.calls).toEqual([["preview-1"]]);
  await expect.element(view.getByRole("button", { name: "Import 2" })).toBeDisabled();
});

test("cancel and zero new records cannot commit anything", async () => {
  const events = actions();
  const view = await render(PasswordImportPreview, {
    labels,
    state: { ...fixture, add: 0 },
    ...events,
  });
  await expect.element(view.getByRole("button", { name: "Import 0" })).toBeDisabled();
  await view.getByRole("button", { name: "Cancel" }).click();
  expect(events.oncancel).toHaveBeenCalledOnce();
  expect(events.oncommit).not.toHaveBeenCalled();
});

test("cancellation consumes the CSV ticket before an asynchronous dismissal", async () => {
  const events = actions();
  const view = await render(PasswordImportPreview, { labels, state: fixture, ...events });
  await view.getByRole("button", { name: "Cancel" }).click();
  await expect.element(view.getByRole("button", { name: "Import 2" })).toBeDisabled();
  await view.rerender({ labels, state: { ...fixture, ticket: "new", invalid: -1 }, ...events });
  await expect.element(view.getByRole("button", { name: "Import 2" })).toBeDisabled();
  expect(events.oncommit).not.toHaveBeenCalled();
});

test("a refused CSV never offers import but allows another synthetic file selection", async () => {
  const events = actions();
  const view = await render(PasswordImportPreview, {
    labels,
    state: { kind: "refused" },
    ...events,
  });
  await expect.element(view.getByRole("alert")).toHaveTextContent(labels.refused);
  expect(view.getByRole("button", { name: /^Import \d/ }).query()).toBeNull();
  await view.getByRole("button", { name: "Choose CSV" }).click();
  expect(events.onselect).toHaveBeenCalledOnce();
  expect(events.oncommit).not.toHaveBeenCalled();
});

test("completion reminds the person to remove their export manually", async () => {
  const view = await render(PasswordImportPreview, {
    labels,
    state: { kind: "done", count: 2 },
    ...actions(),
  });
  await expect.element(view.getByRole("status")).toHaveTextContent("Imported 2");
  await expect.element(view.getByText(labels.deleteManually)).toBeVisible();
  expect(view.getByRole("button", { name: /delete/i }).query()).toBeNull();
});
