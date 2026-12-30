import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { AccountView } from "$shared/ipc/bindings";
import { applyLanguage } from "$shared/lib/locale.svelte";
import AccountMenu from "../components/AccountMenu.svelte";

const native = vi.hoisted(() => ({ view: null as unknown }));
vi.mock("$domain/account", () => ({
  account: {
    watch: async () => {},
    current: () => native.view as AccountView,
    signIn: vi.fn(),
    call: vi.fn(),
  },
}));

afterEach(() => {
  document.body.style.width = "";
});

async function menu(view: Partial<AccountView>) {
  native.view = { available: true, on: false, ...view };
  document.body.style.width = "302px";
  const { container } = await render(AccountMenu, { onopen: vi.fn() });
  return container.querySelector<HTMLElement>("section")!;
}
const box = (root: HTMLElement, selector: string) =>
  root.querySelector(selector)!.getBoundingClientRect();

test.each(["en", "ru"])("signing in is one row, the button on the right: %s", async (language) => {
  await applyLanguage(language);
  const section = await menu({});
  const [name, note, button] = ["b", "small", "button"].map((part) => box(section, part));
  expect(button!.left).toBeGreaterThanOrEqual(note!.right);
  expect(button!.top).toBeLessThan(note!.top);
  expect(button!.bottom).toBeGreaterThan(name!.bottom);
  expect(note!.height).toBeLessThan(20);
  expect(button!.right).toBeLessThanOrEqual(section.getBoundingClientRect().right);
  expect(section.scrollWidth).toBeLessThanOrEqual(section.clientWidth);
  await applyLanguage("en");
});

test.each([
  { saving: true },
  { trouble: "full" },
  { restart_held: true },
  { last_taken: 1_700_000_000 },
  {},
])("an account that is on keeps its state and both actions: %o", async (state) => {
  const section = await menu({ on: true, ...state } as Partial<AccountView>);
  await expect.element(page.getByRole("status")).not.toBeEmptyDOMElement();
  const buttons = [...section.querySelectorAll("button")];
  expect(buttons).toHaveLength(2);
  for (const button of buttons) {
    expect(button.getBoundingClientRect().top).toBeGreaterThanOrEqual(box(section, "small").bottom);
    expect(button.getBoundingClientRect().right).toBeLessThanOrEqual(
      section.getBoundingClientRect().right,
    );
  }
});
