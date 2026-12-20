import { expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import PasswordAccountPicker from "../components/PasswordAccountPicker.svelte";

const labels = {
  title: "Choose an account",
  close: "Close",
  caption: (origin: string) =>
    "Accounts for " + origin + ". Rich Browser will not submit the form.",
  empty: "No saved account for this exact site.",
  loading: "Checking accounts",
  unavailable: "Filling is unavailable for this page.",
  manage: "Manage passwords",
};

const fixtures = [
  { id: "work", origin: "https://atlas.example", username: "work@atlas.example" },
  { id: "personal", origin: "https://atlas.example", username: "personal@atlas.example" },
  { id: "other", origin: "https://login.atlas.example", username: "other@atlas.example" },
];

test("shows only the authoritative exact-site accounts and chooses one opaque row only on click", async () => {
  const onchoose = vi.fn();
  const view = await render(PasswordAccountPicker, {
    labels,
    origin: "https://atlas.example",
    accounts: fixtures,
    status: "ready",
    onchoose,
    onclose: vi.fn(),
    onmanage: vi.fn(),
  });
  const chooser = view.getByRole("dialog", { name: "Choose an account" });
  await expect.element(chooser).toBeVisible();
  expect(view.getByRole("button", { name: "other@atlas.example" }).query()).toBeNull();
  expect(onchoose).not.toHaveBeenCalled();
  await view.getByRole("button", { name: "personal@atlas.example" }).click();
  expect(onchoose.mock.calls).toEqual([["personal"]]);
});

test("unknown, current-site mismatch, and unqualified states reveal no account names or action", async () => {
  const onchoose = vi.fn();
  const base = {
    labels,
    accounts: fixtures,
    onchoose,
    onclose: vi.fn(),
    onmanage: vi.fn(),
  };
  const view = await render(PasswordAccountPicker, {
    ...base,
    origin: "https://atlas.example:8443",
    status: "ready",
  });
  await expect.element(view.getByText(labels.empty)).toBeVisible();
  expect(view.getByRole("button", { name: "work@atlas.example" }).query()).toBeNull();
  await view.rerender({ ...base, origin: "https://atlas.example", status: "unavailable" });
  await expect.element(view.getByText(labels.unavailable)).toBeVisible();
  expect(view.getByRole("button", { name: "work@atlas.example" }).query()).toBeNull();
  expect(onchoose).not.toHaveBeenCalled();
});

test("Escape dismisses from inside the picker without invoking account or settings actions", async () => {
  const onclose = vi.fn();
  const onchoose = vi.fn();
  const onmanage = vi.fn();
  const view = await render(PasswordAccountPicker, {
    labels,
    origin: "https://atlas.example",
    accounts: fixtures,
    status: "ready",
    onchoose,
    onclose,
    onmanage,
  });
  const close = view.getByRole("button", { name: "Close" }).element() as HTMLButtonElement;
  close.focus();
  await userEvent.keyboard("{Escape}");
  expect(onclose).toHaveBeenCalledOnce();
  expect(onchoose).not.toHaveBeenCalled();
  expect(onmanage).not.toHaveBeenCalled();
});
