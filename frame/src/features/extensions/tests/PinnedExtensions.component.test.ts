import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import PinnedExtensions from "../components/PinnedExtensions.svelte";

const native = vi.hoisted(() => ({
  actions: [] as unknown[],
  pinned: [] as string[],
  invoke: vi.fn(async (..._args: unknown[]) => {}),
  shortcut: null as null | {
    runtime: { install_id: string; generation: string };
    action_revision: string;
    projection_revision: string;
  },
  consume: vi.fn((_revision: string) => true),
}));
vi.mock("$domain/webext", () => {
  const installed = (install: string) => ({
    id: `ext-${install}`,
    install_id: install,
    name: `Extension ${install}`,
    enabled: true,
    icon: null,
    pinned: native.pinned.includes(install),
  });
  return {
    webext: {
      list: () =>
        (native.actions as { runtime: { install_id: string } }[]).map((action) =>
          installed(action.runtime.install_id),
        ),
      byInstall: installed,
      MAX_PINNED: 3,
    },
  };
});
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile" }), activeId: () => "tab" },
}));
vi.mock("$domain/extensions", () => ({
  extensions: {
    activeActions: () => native.actions,
    isInvoking: () => false,
    invoke: native.invoke,
    menu: vi.fn(),
    actionShortcut: () => native.shortcut,
    consumeActionShortcut: native.consume,
  },
}));

const action = (id: string) => ({
  runtime: { install_id: id, generation: "g" },
  revision: "r1",
  label: `Extension ${id}`,
  badge: id === "a" ? "3" : "",
  unread_badge: false,
  enabled: true,
  presents_popup: true,
  icon_rgba_base64: null,
});

afterEach(() => {
  native.shortcut = null;
  vi.clearAllMocks();
});

test("only pinned extensions get a button, three at most, badges included", async () => {
  native.actions = ["a", "b", "c", "d", "e"].map(action);
  native.pinned = ["a", "c", "d", "e"];
  const screen = await render(PinnedExtensions);
  const buttons = screen.container.querySelectorAll("button[data-pinned-extension]");
  expect([...buttons].map((button) => button.getAttribute("data-pinned-extension"))).toEqual([
    "a",
    "c",
    "d",
  ]);
  await expect.element(screen.getByRole("button", { name: "Extension a" })).toHaveTextContent("3");
  await screen.getByRole("button", { name: "Extension c" }).click();
  expect(native.invoke).toHaveBeenCalledExactlyOnceWith(
    "profile",
    "tab",
    native.actions[2],
    expect.any(DOMRect),
  );
});

test("nothing pinned draws nothing", async () => {
  native.actions = [action("a")];
  native.pinned = [];
  const screen = await render(PinnedExtensions);
  expect(screen.container.querySelector(".pins")).toBeNull();
});

test("an extension's key opens its action with nothing pinned and no panel", async () => {
  native.actions = [action("a")];
  native.pinned = [];
  native.shortcut = {
    runtime: { install_id: "a", generation: "g" },
    action_revision: "r1",
    projection_revision: "p1",
  };
  await render(PinnedExtensions);
  await expect.poll(() => native.invoke.mock.calls.length).toBe(1);
  expect(native.consume).toHaveBeenCalledWith("p1");
});

test("a narrow row keeps the pins that fit, whole, and drops the rest", async () => {
  native.actions = ["a", "b", "c"].map(action);
  native.pinned = ["a", "b", "c"];
  const screen = await render(PinnedExtensions);
  const pins = screen.container.querySelector<HTMLElement>(".pins")!;
  const drawn = () => pins.querySelectorAll("button[data-pinned-extension]").length;
  await expect.poll(drawn).toBe(3);
  screen.container.style.display = "flex";
  screen.container.style.inlineSize = "77px";
  await expect.poll(drawn).toBe(2);
  screen.container.style.inlineSize = "20px";
  await expect.poll(drawn).toBe(0);
});
