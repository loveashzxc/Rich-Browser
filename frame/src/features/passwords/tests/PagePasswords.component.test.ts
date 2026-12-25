import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type { PagePasswordAction, PagePasswordReply } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { pagePasswords } from "$domain/page-passwords";
import PagePasswords from "../components/PagePasswords.svelte";

const native = vi.hoisted(() => ({ page: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    surfaceRimSet: async () => {},
    pagePasswords: native.page,
    panelOverlaySet: async () => {},
  });
});

const offer = {
  kind: "offer",
  id: 7,
  update: false,
  origin: "https://atlas.example",
  accounts: ["person@atlas.example"],
} as const satisfies PagePasswordReply;
const accounts = {
  kind: "accounts",
  id: 9,
  origin: "https://atlas.example",
  accounts: [
    { username: "one", note: null },
    { username: "two", note: "Work" },
  ],
} as const;

function answers(by: Partial<Record<PagePasswordAction["kind"], unknown>>) {
  native.page.mockImplementation(async (_tab: string, action: PagePasswordAction) => ({
    status: "ok",
    data: by[action.kind] ?? { kind: "done" },
  }));
}
const asked = (kind: string) => native.page.mock.calls.filter(([, action]) => action.kind === kind);

function card(kind: "offer" | "fill") {
  const onclose = vi.fn();
  const onmanage = vi.fn();
  return {
    onclose,
    onmanage,
    view: render(PagePasswords, { tab: "tab-1", kind, profile: "Personal", onclose, onmanage }),
  };
}

beforeEach(async () => {
  native.page.mockReset();
  await pagePasswords.init();
});
afterEach(() => pagePasswords.dispose());

test("saving is asked for, sent once with its own ticket, and confirmed on screen", async () => {
  answers({ offer });
  const { view, onclose } = card("offer");
  const screen = await view;
  await expect.element(screen.getByText("person@atlas.example")).toBeVisible();
  expect(asked("save")).toEqual([]);
  await screen.getByRole("button", { name: "Save", exact: true }).click();
  await expect.element(screen.getByRole("heading", { name: "Password saved" })).toBeVisible();
  await page.screenshot({ path: "../../../../../target/look/passwords/saved.png" });
  expect(asked("save")).toEqual([["tab-1", { kind: "save", id: 7, account: 0 }]]);
  expect(onclose).not.toHaveBeenCalled();
});

test("cancelling an offer saves nothing", async () => {
  answers({ offer });
  const { view, onclose } = card("offer");
  const screen = await view;
  await screen.getByRole("button", { name: "Cancel" }).click();
  expect(asked("dismiss")).toEqual([["tab-1", { kind: "dismiss", id: 7 }]]);
  expect(asked("save")).toEqual([]);
  expect(onclose).toHaveBeenCalledOnce();
});

test("a second sign-in replaces the offer on screen", async () => {
  answers({ offer });
  const screen = await card("offer").view;
  await expect.element(screen.getByText("person@atlas.example")).toBeVisible();
  answers({ offer: { ...offer, id: 8, accounts: ["other@atlas.example"] } });
  emitNativeEvent("pagePasswordsChanged", { tab: "tab-1", ready: true, offer: true });
  await expect.element(screen.getByText("other@atlas.example")).toBeVisible();
  await screen.getByRole("button", { name: "Save", exact: true }).click();
  await expect.poll(() => asked("save")).toEqual([["tab-1", { kind: "save", id: 8, account: 0 }]]);
});

test("filling sends the chosen login, says so by name, then closes", async () => {
  answers({ find: accounts });
  const { view, onclose } = card("fill");
  const screen = await view;
  await screen.getByText("two", { exact: true }).click();
  await expect.element(screen.getByRole("heading", { name: "Filled in" })).toBeVisible();
  await expect.element(screen.getByRole("status")).toHaveTextContent("two");
  window.dispatchEvent(new FocusEvent("blur"));
  expect(onclose).not.toHaveBeenCalled();
  await expect.poll(() => onclose.mock.calls.length, { timeout: 4000 }).toBe(1);
  expect(asked("fill")).toEqual([["tab-1", { kind: "fill", id: 9, account: 1 }]]);
});

test.each([
  ["cancelled", "Windows Hello was cancelled. Nothing changed."],
  ["changed", "The login or the page has changed since. Try again."],
  ["unavailable", "Windows Hello or the vault isn't available right now. Nothing changed."],
])("a fill refused as %s says so", async (reason, text) => {
  answers({ find: accounts, fill: { kind: "refused", reason } });
  const { view, onclose } = card("fill");
  const screen = await view;
  await screen.getByText("one", { exact: true }).click();
  await expect.element(screen.getByText(text)).toBeVisible();
  expect(onclose).not.toHaveBeenCalled();
});

test("leaving the window closes an open choice", async () => {
  answers({ find: accounts });
  const { view, onclose } = card("fill");
  await expect.element((await view).getByText("one", { exact: true })).toBeVisible();
  window.dispatchEvent(new FocusEvent("blur"));
  expect(onclose).toHaveBeenCalledOnce();
});

test("a refusal outlives the focus Windows Hello returns late, until the person closes it", async () => {
  let finish!: (reply: unknown) => void;
  answers({ find: accounts });
  const { view, onclose } = card("fill");
  const screen = await view;
  await expect.element(screen.getByText("one", { exact: true })).toBeVisible();
  native.page.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  await screen.getByText("one", { exact: true }).click();
  window.dispatchEvent(new FocusEvent("blur"));
  expect(onclose).not.toHaveBeenCalled();
  finish({ status: "ok", data: { kind: "refused", reason: "cancelled" } });
  await expect.element(screen.getByText(/was cancelled/)).toBeVisible();
  window.dispatchEvent(new FocusEvent("blur"));
  await expect.element(screen.getByText(/was cancelled/)).toBeVisible();
  expect(onclose).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Close" }).click();
  expect(onclose).toHaveBeenCalledOnce();
});

test("a page without a form and a site without logins are told apart", async () => {
  answers({ find: { kind: "nothing" } });
  const first = await card("fill").view;
  await expect
    .element(first.getByText("There's no sign-in form to fill in on this page."))
    .toBeVisible();
  await first.unmount();
  answers({ find: { kind: "no_accounts", origin: "https://atlas.example" } });
  const second = await card("fill").view;
  await expect.element(second.getByText("No saved logins for atlas.example.")).toBeVisible();
});

test("an unused choice is given back when the card goes", async () => {
  answers({ find: accounts });
  pagePasswords.toggle("tab-1");
  const screen = await card("fill").view;
  await expect.element(screen.getByText("one", { exact: true })).toBeVisible();
  await screen.unmount();
  expect(asked("cancel")).toEqual([["tab-1", { kind: "cancel", id: 9 }]]);
  expect(pagePasswords.card("tab-1")).toBeNull();
});

test("each tab keeps its own state and a late event after disposal is ignored", () => {
  emitNativeEvent("pagePasswordsChanged", { tab: "a", ready: true, offer: false });
  emitNativeEvent("pagePasswordsChanged", { tab: "b", ready: false, offer: true });
  expect([pagePasswords.ready("a"), pagePasswords.ready("b")]).toEqual([true, false]);
  expect([pagePasswords.card("a"), pagePasswords.card("b")]).toEqual([null, "offer"]);
  pagePasswords.toggle("a");
  expect(pagePasswords.card("a")).toBe("fill");
  emitNativeEvent("pagePasswordsChanged", { tab: "a", ready: false, offer: false });
  expect(pagePasswords.card("a")).toBeNull();
  pagePasswords.dispose();
  emitNativeEvent("pagePasswordsChanged", { tab: "b", ready: true, offer: true });
  expect(pagePasswords.card("b")).toBeNull();
});
