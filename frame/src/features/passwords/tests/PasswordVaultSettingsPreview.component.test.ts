import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import PasswordVaultSettingsPreview from "../components/PasswordVaultSettingsPreview.svelte";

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
  protect: "A password is shown only after Windows Hello.",
  importLabel: "Import CSV",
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

function actions() {
  return { onreveal: vi.fn(), onimport: vi.fn(), onhealth: vi.fn() };
}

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
