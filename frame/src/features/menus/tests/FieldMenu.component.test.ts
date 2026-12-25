import { beforeEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import { emitNativeEvent } from "$shared/testing/native-events";
import FieldMenu from "../components/FieldMenu.svelte";

const native = vi.hoisted(() => ({ clipboard: vi.fn(), overlay: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    clipboardText: native.clipboard,
    surfaceRimSet: async () => {},
    menuOverlaySet: native.overlay,
    chromeMenuHost: async () => {},
  });
});

const menu = () => page.getByRole("menu", { name: "Menu" });
const row = (name: string) => page.getByRole("menuitem", { name, exact: true });
const settled = () => new Promise((done) => setTimeout(done, 60));
const offered = () =>
  [...menu().element().querySelectorAll('[role="menuitem"]:not([aria-disabled="true"])')].map(
    (element) => element.textContent!.replace(/\s*Ctrl\+.\s*$/u, "").trim(),
  );

const settings = vi.fn();
let box: HTMLFormElement;

beforeEach(async () => {
  vi.clearAllMocks();
  native.overlay.mockResolvedValue(undefined);
  native.clipboard.mockResolvedValue("from the clipboard");
  document.querySelector("form[data-test]")?.remove();
  box = document.createElement("form");
  box.dataset.test = "";
  box.addEventListener("submit", (event) => event.preventDefault());
  document.body.append(box);
  await page.viewport(900, 600);
  await settled();
  await render(FieldMenu, { onsearchsettings: settings });
});

function field(markup: string): HTMLInputElement {
  box.innerHTML = markup;
  return box.firstElementChild as HTMLInputElement;
}

async function typed(markup: string, text: string): Promise<HTMLInputElement> {
  const input = field(markup);
  input.focus();
  await userEvent.keyboard(text);
  return input;
}

async function open(on: Element, at = { clientX: 40, clientY: 40 }) {
  const event = new MouseEvent("contextmenu", { bubbles: true, cancelable: true, ...at });
  on.dispatchEvent(event);
  expect(event.defaultPrevented).toBe(true);
  await expect.element(menu()).toBeInTheDocument();
  await expect.poll(() => menu().element().contains(document.activeElement)).toBe(true);
  // Torn down sooner, its outside-press layer would arm in the next test.
  await settled();
}

async function choose(name: string) {
  await row(name).click();
  await expect.element(menu()).not.toBeInTheDocument();
}

test("a field offers what it can do now, and says nothing of the clipboard", async () => {
  const input = field('<input type="text" value="some words">');
  input.focus();
  input.setSelectionRange(0, 0);
  await open(input);
  expect(offered()).toEqual(["Paste", "Select All"]);
  expect(menu().element().querySelectorAll('[role="menuitem"]')).toHaveLength(7);
  expect(menu().element().textContent).not.toContain("clipboard");
  expect(native.clipboard).not.toHaveBeenCalled();
});

test("a selection can be cut, copied and deleted; an empty field has none to select", async () => {
  const input = field('<input type="text" value="some words">');
  input.focus();
  input.setSelectionRange(0, 4);
  await open(input);
  expect(offered()).toEqual(["Cut", "Copy", "Paste", "Delete", "Select All"]);
  await userEvent.keyboard("{Escape}");
  await expect.element(menu()).not.toBeInTheDocument();
  expect([input.selectionStart, input.selectionEnd]).toEqual([0, 4]);
  input.value = "";
  await settled();
  await open(input);
  expect(offered()).toEqual(["Paste"]);
});

test("a password is neither copied nor cut", async () => {
  const input = field('<input type="password" value="secret">');
  input.focus();
  input.select();
  await open(input);
  expect(offered()).toEqual(["Paste", "Delete", "Select All"]);
});

test("a field that cannot be edited can only be copied from", async () => {
  const input = field('<input type="text" value="fixed" readonly>');
  input.focus();
  input.select();
  await open(input);
  expect(offered()).toEqual(["Copy", "Select All"]);
});

test("a paste lands on the selection, is heard, and is undone in one step", async () => {
  const input = await typed('<input type="text">', "some words");
  const heard = vi.fn();
  input.addEventListener("input", heard);
  input.setSelectionRange(5, 10);
  native.clipboard.mockResolvedValue("  two\r\nlines ");
  await open(input);
  await choose("Paste");
  await expect.poll(() => input.value).toBe("some   two lines ");
  expect(heard).toHaveBeenCalledOnce();
  expect(document.activeElement).toBe(input);
  await userEvent.keyboard("{Control>}z{/Control}");
  expect(input.value).toBe("some words");
});

test("a text area keeps the lines of what is pasted", async () => {
  const input = await typed("<textarea></textarea>", "a");
  native.clipboard.mockResolvedValue("\none\ntwo");
  await open(input);
  await choose("Paste");
  await expect.poll(() => input.value).toBe("a\none\ntwo");
});

for (const [name, answer] of [
  ["no text", () => Promise.resolve(null)],
  ["empty text", () => Promise.resolve("")],
  ["a refusal", () => Promise.reject(new Error("refused"))],
] as const)
  test(`a paste of ${name} changes nothing`, async () => {
    const input = await typed('<input type="text">', "kept");
    input.select();
    native.clipboard.mockImplementation(answer);
    await open(input);
    await choose("Paste");
    await settled();
    expect(input.value).toBe("kept");
  });

test("text that arrives once the person has moved on is dropped", async () => {
  const input = await typed('<input type="text">', "kept");
  let arrive = (_text: string) => {};
  native.clipboard.mockReturnValue(new Promise<string>((done) => (arrive = done)));
  await open(input);
  await choose("Paste");
  input.blur();
  arrive("late");
  await settled();
  expect(input.value).toBe("kept");
});

test("delete, undo and redo go through the field's own history", async () => {
  const input = await typed('<input type="text">', "some words");
  input.setSelectionRange(4, 10);
  await open(input);
  await choose("Delete");
  expect(input.value).toBe("some");
  await settled();
  await open(input);
  await choose("Undo");
  expect(input.value).toBe("some words");
  await settled();
  await open(input);
  await choose("Redo");
  expect(input.value).toBe("some");
});

test("a cut takes the words and can be undone", async () => {
  const input = await typed('<input type="text">', "some words");
  input.setSelectionRange(4, 10);
  await open(input);
  await choose("Cut");
  expect(input.value).toBe("some");
  await userEvent.keyboard("{Control>}z{/Control}");
  expect(input.value).toBe("some words");
});

test("what was typed is announced once the field is really left", async () => {
  const input = await typed('<input type="text">', "new");
  const changed = vi.fn();
  input.addEventListener("change", changed);
  await open(input);
  await userEvent.keyboard("{Escape}");
  await expect.element(menu()).not.toBeInTheDocument();
  expect(changed).not.toHaveBeenCalled();
  input.blur();
  expect(changed).toHaveBeenCalledOnce();
});

test("only the address offers to go and the search settings", async () => {
  const input = await typed('<input type="text" data-zephium-address>', "old");
  const submitted = vi.fn();
  box.addEventListener("submit", () => submitted(input.value));
  native.clipboard.mockResolvedValue(" example.com/\npath ");
  await open(input);
  expect(offered()).toContain("Search Settings");
  await choose("Paste and Go");
  await expect.poll(() => submitted.mock.calls).toEqual([[" example.com/ path "]]);

  submitted.mockClear();
  native.clipboard.mockResolvedValue(" \n ");
  await settled();
  await open(input);
  await choose("Paste and Go");
  await settled();
  expect(submitted).not.toHaveBeenCalled();
  expect(input.value).toBe(" example.com/ path ");

  await open(input);
  await choose("Search Settings");
  expect(settings).toHaveBeenCalledOnce();
});

test("an editor of rich text takes a paste its own way first", async () => {
  const editor = field('<div contenteditable="true"><p>words</p></div>');
  editor.focus();
  window.getSelection()!.selectAllChildren(editor);
  const pasted = vi.fn();
  editor.addEventListener("paste", (event) => {
    pasted(event.clipboardData?.getData("text/plain"));
    event.preventDefault();
  });
  await open(editor.querySelector("p")!);
  expect(offered()).toContain("Copy");
  await choose("Paste");
  await expect.poll(() => pasted.mock.calls).toEqual([["from the clipboard"]]);
  expect(editor.textContent).toBe("words");
});

test("selected words outside a field can be copied, and nothing else", async () => {
  const words = field('<p data-selectable>some words</p><p id="other">rest</p>');
  window.getSelection()!.selectAllChildren(words);
  const copied = vi.fn();
  document.addEventListener("copy", () => copied(window.getSelection()?.toString()), {
    once: true,
  });
  await open(words);
  expect(offered()).toEqual(["Copy"]);
  await choose("Copy");
  expect(copied.mock.calls).toEqual([["some words"]]);
  const elsewhere = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
  document.querySelector("#other")!.dispatchEvent(elsewhere);
  expect(elsewhere.defaultPrevented).toBe(false);
});

test("a field's menu comes before that of the row it stands in, and one at a time", async () => {
  box.innerHTML = "<div><input type='text' value='name'></div><input type='text' value='b'>";
  const heard = vi.fn();
  box.firstElementChild!.addEventListener("contextmenu", heard);
  const [first, second] = box.querySelectorAll("input");
  await open(first!);
  expect(heard).not.toHaveBeenCalled();
  await open(second!, { clientX: 300, clientY: 200 });
  expect(document.querySelectorAll('[role="menu"]')).toHaveLength(1);
  expect(menu().element().getBoundingClientRect().left).toBe(300);
  await userEvent.keyboard("{Escape}");
  await expect.element(menu()).not.toBeInTheDocument();
  await expect.poll(() => document.activeElement).toBe(second);
});

test("a scroll over the page, which only native hears, closes it", async () => {
  const input = field('<input type="text" value="kept">');
  input.focus();
  // Whoever listens for native's menus is the interface menu beside this one.
  const { chromeMenu } = await import("$domain/chrome-menu");
  await chromeMenu.init().catch(() => {});
  await open(input);
  emitNativeEvent("chromeMenu", { request: 0, menu: null });
  await expect.element(menu()).not.toBeInTheDocument();
  expect(document.activeElement).toBe(input);
  chromeMenu.dispose();
});

test("it stays in the window and the page is cut to it", async () => {
  const input = field('<input type="text" value="kept">');
  input.focus();
  await open(input, { clientX: 899, clientY: 599 });
  const at = menu().element().getBoundingClientRect();
  expect(at.right).toBeLessThanOrEqual(892);
  expect(at.bottom).toBeLessThanOrEqual(592);
  expect(native.overlay.mock.lastCall?.slice(0, 3)).toEqual(["solid", at.left, at.top]);
});
