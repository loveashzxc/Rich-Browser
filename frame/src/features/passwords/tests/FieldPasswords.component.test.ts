import "$styles/global.css";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import type { PagePasswordAction, PagePasswordReply } from "$shared/ipc/bindings";
import { pagePasswords, type PressedField } from "$domain/page-passwords";
import { emitNativeEvent } from "$shared/testing/native-events";
import FieldPasswords from "../components/FieldPasswords.svelte";

const native = vi.hoisted(() => ({ page: vi.fn(), overlay: vi.fn(async () => {}) }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    surfaceRimSet: async () => {},
    pagePasswords: native.page,
    panelOverlaySet: native.overlay,
  });
});

const accounts = {
  kind: "accounts",
  id: 9,
  origin: "https://atlas.example",
  accounts: [
    { username: "bogdan", note: null },
    { username: "work@atlas.example", note: "Work" },
  ],
} as const satisfies PagePasswordReply;
const suggested = { kind: "suggested", id: 4, password: "Tq7-mfRe2-Wux9-kLa4" } as const;
const SETTLE = 520;

const pressed: PressedField = {
  id: 1,
  field: { x: 40, y: 120, width: 360, height: 46 },
  page: { x: 0, y: 48, width: 600, height: 500 },
  fresh: false,
  entered: null,
  left: false,
};

function answers(by: Partial<Record<PagePasswordAction["kind"], unknown>>) {
  native.page.mockImplementation(async (_tab: string, action: PagePasswordAction) => ({
    status: "ok",
    data: by[action.kind] ?? { kind: "done" },
  }));
}
const sent = (kind: string) =>
  native.page.mock.calls.map(([, action]) => action).filter((action) => action.kind === kind);
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

async function shown(field: Partial<PressedField> = {}) {
  const onclose = vi.fn();
  const onmanage = vi.fn();
  const props = { tab: "tab-1", field: { ...pressed, ...field }, onclose, onmanage };
  const view = await render(FieldPasswords, props);
  return {
    onclose,
    onmanage,
    view,
    later: (change: Partial<PressedField>) =>
      view.rerender({ field: { ...pressed, ...field, ...change } }),
  };
}

beforeEach(async () => {
  native.page.mockReset();
  native.overlay.mockClear();
  await page.viewport(800, 600);
});
afterEach(() => pagePasswords.dispose());

test("the site's accounts hang under the field and take no focus", async () => {
  answers({ find: accounts });
  const { view } = await shown();
  const window = view.getByRole("dialog", { name: "Fill in a saved login" });
  await expect.element(window.getByRole("button", { name: /bogdan/ })).toBeVisible();
  await expect.element(window.getByRole("button", { name: /Work/ })).toBeVisible();
  expect(document.activeElement).toBe(document.body);
  await wait(300);
  const box = window.element().getBoundingClientRect();
  expect([box.left, box.top, box.width].map(Math.round)).toEqual([40, 174, 360]);
  expect(native.overlay).toHaveBeenLastCalledWith(
    "solid",
    40,
    174,
    360,
    Math.round(box.height),
    22,
  );
  expect(native.page.mock.calls).toEqual([["tab-1", { kind: "find" }]]);
  await page.screenshot({ path: "../../../../../target/look/passwords/field.png" });
});

test.each([
  ["no saved login", false, { find: { kind: "no_accounts", origin: "https://atlas.example" } }],
  ["no form", false, { find: { kind: "nothing" } }],
  ["a refusal", false, { find: { kind: "refused", reason: "changed" } }],
  ["no field for a new password", true, { suggest: { kind: "nothing" } }],
])("with %s nothing appears", async (_, fresh, by) => {
  answers(by);
  const { onclose } = await shown({ fresh });
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  expect(document.querySelector("[role=dialog]")).toBeNull();
  expect(native.overlay).not.toHaveBeenCalled();
});

test("a choice waits for Windows Hello and is sent once", async () => {
  let finish!: (reply: unknown) => void;
  answers({ find: accounts });
  const { view, onclose } = await shown();
  const account = view.getByRole("button", { name: /Work/ });
  await expect.element(account).toBeVisible();
  await wait(SETTLE);
  native.page.mockReturnValueOnce(new Promise((resolve) => (finish = resolve)));
  await account.click();
  await expect.element(view.getByText("Confirm with Windows Hello")).toBeVisible();
  await expect.element(view.getByRole("button", { name: /bogdan/ })).toBeDisabled();
  window.dispatchEvent(new FocusEvent("blur"));
  expect(onclose).not.toHaveBeenCalled();
  finish({ status: "ok", data: { kind: "done" } });
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  expect(sent("fill")).toEqual([{ kind: "fill", id: 9, account: 1 }]);
});

test("a press meant for the page chooses nothing", async () => {
  answers({ find: accounts });
  const { view } = await shown();
  const account = view.getByRole("button", { name: /bogdan/ });
  await expect.element(account).toBeVisible();
  (account.element() as HTMLElement).click();
  await wait(50);
  expect(sent("fill")).toEqual([]);
  await wait(SETTLE);
  (account.element() as HTMLElement).click();
  await expect.poll(() => sent("fill").length).toBe(1);
});

test("a refusal stays readable, and nothing more can be chosen", async () => {
  answers({ find: accounts, fill: { kind: "refused", reason: "cancelled" } });
  const { view, onclose, later } = await shown();
  await expect.element(view.getByRole("button", { name: /bogdan/ })).toBeVisible();
  await wait(SETTLE);
  await view.getByRole("button", { name: /bogdan/ }).click();
  // The window lost to Windows Hello is told late.
  await expect.element(view.getByRole("alert")).toHaveTextContent("was cancelled");
  await expect.element(view.getByRole("button", { name: /bogdan/ })).not.toBeInTheDocument();
  expect(onclose).not.toHaveBeenCalled();
  await later({ left: true });
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
});

test("leaving the field closes it, but not while Windows Hello is open", async () => {
  answers({ find: accounts });
  const { view, onclose, later } = await shown();
  await expect.element(view.getByRole("button", { name: /bogdan/ })).toBeVisible();
  await wait(SETTLE);
  native.page.mockReturnValueOnce(new Promise(() => {}));
  await view.getByRole("button", { name: /bogdan/ }).click();
  await later({ left: true });
  await wait(50);
  expect(onclose).not.toHaveBeenCalled();
  await view.unmount();
  expect(sent("cancel")).toEqual([{ kind: "cancel", id: 9 }]);

  const second = await shown();
  await expect.element(second.view.getByRole("button", { name: /bogdan/ })).toBeVisible();
  await second.later({ left: true });
  await expect.poll(() => second.onclose.mock.calls.length).toBe(1);
});

test("a press elsewhere in the browser or another window size closes it", async () => {
  answers({ find: accounts });
  for (const leave of [
    () => document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })),
    () => window.dispatchEvent(new Event("resize")),
  ]) {
    const { view, onclose } = await shown();
    await expect.element(view.getByRole("button", { name: /bogdan/ })).toBeVisible();
    leave();
    expect(onclose).toHaveBeenCalledOnce();
    await view.unmount();
  }
});

test("an arrow brings the keyboard in; arrows move, Enter chooses, Escape goes back", async () => {
  answers({ find: accounts });
  const { view, onclose, later } = await shown();
  const first = view.getByRole("button", { name: /bogdan/ });
  await expect.element(first).toBeVisible();
  expect(sent("focus")).toEqual([]);
  await later({ entered: { last: false } });
  await expect.element(first).toHaveFocus();
  expect(sent("focus")).toEqual([{ kind: "focus", page: false }]);
  window.dispatchEvent(new FocusEvent("focus"));
  await userEvent.keyboard("{ArrowDown}");
  await expect.element(view.getByRole("button", { name: /Work/ })).toHaveFocus();
  await userEvent.keyboard("{ArrowDown}");
  await expect.element(first).toHaveFocus();
  await wait(SETTLE);
  await userEvent.keyboard("{ArrowDown}{Enter}");
  await expect.poll(() => sent("fill")).toEqual([{ kind: "fill", id: 9, account: 1 }]);
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  await view.unmount();

  const second = await shown({ entered: null });
  await expect.element(second.view.getByRole("button", { name: /bogdan/ })).toBeVisible();
  await second.later({ entered: { last: false } });
  window.dispatchEvent(new FocusEvent("focus"));
  await userEvent.keyboard("{Escape}");
  expect(second.onclose).toHaveBeenCalledOnce();
  expect(sent("focus").at(-1)).toEqual({ kind: "focus", page: true });
});

test("a new password is shown, can be another one, and is used as shown", async () => {
  answers({ suggest: suggested });
  const { view, onclose } = await shown({ fresh: true });
  await expect.element(view.getByText(suggested.password)).toBeVisible();
  await wait(300);
  await page.screenshot({ path: "../../../../../target/look/passwords/field-new.png" });
  answers({ suggest: { ...suggested, id: 5, password: "Another-invented-one" } });
  await view.getByRole("button", { name: "Another one" }).click();
  await expect.element(view.getByText("Another-invented-one")).toBeVisible();
  await wait(SETTLE);
  await view.getByRole("button", { name: "Use", exact: true }).click();
  await expect.poll(() => onclose.mock.calls.length).toBe(1);
  expect(sent("use")).toEqual([{ kind: "use", id: 5 }]);
  expect(sent("save")).toEqual([]);
  expect(sent("fill")).toEqual([]);
});

test("a field low on the page gets it above, and a tiny page gets none", async () => {
  answers({ find: accounts });
  const { view } = await shown({ field: { x: 40, y: 480, width: 200, height: 40 } });
  const window = view.getByRole("dialog");
  await expect.element(window).toBeVisible();
  await wait(300);
  const box = window.element().getBoundingClientRect();
  expect(box.bottom).toBeCloseTo(472, 0);
  expect(Math.round(box.width)).toBe(300);
  await view.unmount();
  const small = await shown({ page: { x: 0, y: 100, width: 600, height: 120 } });
  await expect.poll(() => small.onclose.mock.calls.length).toBe(1);
  await small.view.unmount();
  expect(sent("cancel").length).toBe(2);
});

test("the domain keeps one field, for its own tab, until it is left", async () => {
  await pagePasswords.init();
  const { field, page: area } = pressed;
  const press = { kind: "pressed", field, page: area, fresh: false } as const;
  emitNativeEvent("pagePasswordField", { tab: "a", change: { kind: "enter", last: true } });
  expect(pagePasswords.field("a")).toBeNull();
  emitNativeEvent("pagePasswordField", { tab: "a", change: press });
  const first = pagePasswords.field("a");
  expect(first).toMatchObject({ field, fresh: false, left: false });
  expect([pagePasswords.field("b"), pagePasswords.field(null)]).toEqual([null, null]);
  emitNativeEvent("pagePasswordField", { tab: "a", change: press });
  expect(pagePasswords.field("a")?.id).toBe(first?.id);
  emitNativeEvent("pagePasswordField", { tab: "b", change: { kind: "left" } });
  expect(pagePasswords.field("a")?.left).toBe(false);
  emitNativeEvent("pagePasswordField", { tab: "a", change: { kind: "enter", last: true } });
  expect(pagePasswords.field("a")?.entered).toEqual({ last: true });
  emitNativeEvent("pagePasswordField", { tab: "a", change: { kind: "left" } });
  expect(pagePasswords.field("a")?.left).toBe(true);
  emitNativeEvent("pagePasswordField", { tab: "a", change: { ...press, fresh: true } });
  expect(pagePasswords.field("a")?.id).not.toBe(first?.id);
  // The card behind the key goes first.
  pagePasswords.toggle("a");
  expect(pagePasswords.field("a")).toBeNull();
  pagePasswords.toggle("a");
  expect(pagePasswords.field("a")).toBeNull();
  emitNativeEvent("pagePasswordField", { tab: "a", change: press });
  emitNativeEvent("pagePasswordsChanged", { tab: "a", ready: true, offer: true });
  expect(pagePasswords.field("a")).toBeNull();
});
