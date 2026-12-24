import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import "$shared/ui/Menu/surface.css";
import ExtensionsSection from "../components/ExtensionsSection.svelte";

type Action = {
  runtime: { install_id: string; generation: string };
  revision: string;
  label: string;
  badge: string;
  unread_badge: boolean;
  enabled: boolean;
  presents_popup: boolean;
  icon_rgba_base64: string | null;
};

const native = vi.hoisted(() => ({
  available: true,
  actions: [] as unknown[],
  shortcut: null as null | {
    runtime: { install_id: string; generation: string };
    action_revision: string;
    projection_revision: string;
  },
  invoke: vi.fn(async (..._args: unknown[]) => {}),
  consume: vi.fn((_revision: string) => true),
  open: vi.fn(async (_page: string) => {}),
  pinned: [] as string[],
  // Installed extensions with no action on this tab, as on a new tab.
  idle: [] as string[],
  failure: null as string | null,
  store: vi.fn(async (_url: string, _foreground: boolean) => {}),
  choose: vi.fn(),
  setPinned: vi.fn(async (_id: string, _pinned: boolean) => {}),
}));
vi.mock("$shared/ipc/bindings", () => ({
  commands: { browserOpenUrl: native.store, extensionButtonMenuPopup: vi.fn(async () => {}) },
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
      isAvailable: () => native.available,
      list: () =>
        [
          ...(native.actions as { runtime: { install_id: string } }[]).map(
            (action) => action.runtime.install_id,
          ),
          ...native.idle,
        ].map(installed),
      byInstall: installed,
      pinnedCount: () => native.pinned.length,
      MAX_PINNED: 3,
      setPinned: native.setPinned,
    },
  };
});
vi.mock("$domain/surface", () => ({ surface: { open: native.open } }));
vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: "profile" }), activeId: () => "tab" },
}));
vi.mock("$domain/extensions", () => ({
  extensions: {
    activeActions: () => native.actions,
    failureReason: () => native.failure,
    isInvoking: () => false,
    actionShortcut: () => native.shortcut,
    consumeActionShortcut: native.consume,
    invoke: native.invoke,
  },
}));

const action = (id: string, over: Partial<Action> = {}): Action => ({
  runtime: { install_id: id, generation: "g" },
  revision: "r1",
  label: `Extension ${id}`,
  badge: "",
  unread_badge: false,
  enabled: true,
  presents_popup: true,
  icon_rgba_base64: null,
  ...over,
});

beforeEach(() => {
  native.available = true;
  native.actions = [];
  native.shortcut = null;
  native.pinned = [];
  native.idle = [];
  native.failure = null;
});
afterEach(() => vi.clearAllMocks());

test("without extensions there is nothing to draw, not even a hairline's worth", async () => {
  native.available = false;
  const screen = await render(ExtensionsSection);
  expect(screen.container.querySelector(".extensions")).toBeNull();
  await expect
    .element(screen.getByRole("button", { name: "Manage extensions" }))
    .not.toBeInTheDocument();
});

test("each extension's action is a button named for it, beside the way to manage them", async () => {
  native.actions = [action("a"), action("b", { enabled: false })];
  const screen = await render(ExtensionsSection);
  await expect
    .element(screen.getByRole("button", { name: "Extension a", exact: true }))
    .toBeEnabled();
  await expect
    .element(screen.getByRole("button", { name: "Extension b", exact: true }))
    .toBeDisabled();
  await expect.element(screen.getByRole("button", { name: "Manage extensions" })).toBeVisible();
});

test("with no extensions there is a short phrase and the way to find some", async () => {
  const screen = await render(ExtensionsSection, { onchoose: native.choose });
  await expect.element(screen.getByText("Add your first extension")).toBeVisible();
  await expect
    .element(screen.getByRole("button", { name: "Manage extensions" }))
    .not.toBeInTheDocument();
  await screen.getByRole("button", { name: "Find new" }).click();
  expect(native.store).toHaveBeenCalledExactlyOnceWith("https://chromewebstore.google.com/", true);
  expect(native.choose).toHaveBeenCalledOnce();
});

test("an extension with no action on this tab stays listed, and cannot be pressed", async () => {
  native.idle = ["a"];
  const screen = await render(ExtensionsSection);
  await expect
    .element(screen.getByRole("button", { name: "Extension a", exact: true }))
    .toBeDisabled();
  await expect.element(screen.getByRole("button", { name: "Pin Extension a" })).toBeEnabled();
  await expect.element(screen.getByRole("button", { name: "Manage extensions" })).toBeVisible();
});

test("a refused action is told in the person's language", async () => {
  native.actions = [action("a")];
  native.failure = "tab_discarded";
  const screen = await render(ExtensionsSection);
  await expect
    .element(screen.getByRole("status"))
    .toHaveTextContent("This tab is sleeping. Switch to it before opening the extension.");
});

test("pressing an action opens it from the page's tab, and leaves the panel", async () => {
  native.actions = [action("a")];
  const screen = await render(ExtensionsSection, { onchoose: native.choose });
  await screen.getByRole("button", { name: "Extension a", exact: true }).click();
  expect(native.invoke).toHaveBeenCalledExactlyOnceWith(
    "profile",
    "tab",
    native.actions[0],
    expect.any(DOMRect),
  );
  expect(native.choose).toHaveBeenCalledOnce();
});

test("Manage extensions opens the extensions page and leaves the panel", async () => {
  native.actions = [action("a")];
  const screen = await render(ExtensionsSection, { onchoose: native.choose });
  await screen.getByRole("button", { name: "Manage extensions" }).click();
  expect(native.open).toHaveBeenCalledExactlyOnceWith("extensions");
  expect(native.choose).toHaveBeenCalledOnce();
});

// The panel's width at the default 240px column, less its own padding.
const panelWidth = "228px";

const rect = (element: Element) => element.getBoundingClientRect();

test("a row for each extension, then the way to manage them", async () => {
  native.actions = [action("a"), action("b"), action("c")];
  const screen = await render(ExtensionsSection);
  screen.container.style.inlineSize = panelWidth;
  const foot = rect(screen.getByRole("button", { name: "Manage extensions" }).element());
  const items = [
    ...screen.container.querySelectorAll<HTMLElement>("button[data-extension-install]"),
  ];
  expect(items).toHaveLength(3);
  for (const [index, item] of items.entries()) {
    expect(rect(item).bottom).toBeLessThanOrEqual(foot.top);
    if (index > 0) expect(rect(item).top).toBeGreaterThanOrEqual(rect(items[index - 1]!).bottom);
    expect(item.textContent).toContain(`Extension ${["a", "b", "c"][index]}`);
  }
});

test("a row pins its extension to the toolbar, up to three", async () => {
  native.actions = [action("a"), action("b"), action("c"), action("d")];
  native.pinned = ["b", "c", "d"];
  const screen = await render(ExtensionsSection);
  const free = screen.getByRole("button", { name: "Pin Extension a" });
  await expect.element(free).toBeDisabled();
  await expect.element(free).toHaveAttribute("aria-pressed", "false");
  const held = screen.getByRole("button", { name: "Pin Extension b" });
  await expect.element(held).toHaveAttribute("aria-pressed", "true");
  await held.click();
  expect(native.setPinned).toHaveBeenCalledExactlyOnceWith("ext-b", false);
});

test("many extensions stay inside the panel", async () => {
  native.actions = Array.from({ length: 12 }, (_, index) => action(`x${index}`));
  const screen = await render(ExtensionsSection);
  screen.container.style.inlineSize = panelWidth;
  await expect
    .element(screen.getByRole("button", { name: "Extension x11", exact: true }))
    .toBeInTheDocument();
  const box = rect(screen.container.querySelector(".extensions")!);
  for (const item of screen.container.querySelectorAll("button[data-extension-install]")) {
    expect(rect(item).left).toBeGreaterThanOrEqual(box.left);
    expect(rect(item).right).toBeLessThanOrEqual(box.right);
  }
});

test("the row under the pointer has its own plate, and the others keep none", async () => {
  native.actions = [action("a"), action("b")];
  const screen = await render(ExtensionsSection);
  screen.container.style.inlineSize = panelWidth;
  const a = screen.getByRole("button", { name: "Extension a", exact: true });
  const b = screen.getByRole("button", { name: "Extension b", exact: true });
  // Whether a row has a plate of its own: the fill is not fully transparent.
  const lit = (locator: typeof a) => {
    const fill = getComputedStyle(locator.element().parentElement!).backgroundColor;
    return Number(/,\s*([\d.]+)\)$/u.exec(fill)?.[1] ?? 1) > 0;
  };
  expect(lit(a) || lit(b)).toBe(false);
  await a.hover();
  await expect.poll(() => lit(a)).toBe(true);
  expect(lit(b)).toBe(false);
});

test("the keyboard reaches each extension and the manager, each with a ring", async () => {
  native.actions = [action("a")];
  const screen = await render(ExtensionsSection);
  for (const name of ["Extension a", "Pin Extension a", "Manage extensions", "Find new"]) {
    const control = screen.getByRole("button", { name, exact: true });
    control.element().focus({ focusVisible: true } as FocusOptions);
    await expect.element(control).toHaveFocus();
    expect(getComputedStyle(control.element()).outlineStyle).toBe("solid");
  }
});
