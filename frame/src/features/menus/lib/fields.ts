/** What a menu can do for a text field of chrome, or for selected words. */
import {
  ClipboardPasteIcon,
  Copy01Icon,
  Delete02Icon,
  LinkSquare02Icon,
  Redo02Icon,
  ScissorIcon,
  Settings02Icon,
  TextSelectionIcon,
  Undo02Icon,
} from "@hugeicons/core-free-icons";
import * as m from "$shared/i18n/messages";
import { commands } from "$shared/ipc/bindings";
import type { MenuEntry } from "$shared/ui/Menu";

type TextField = HTMLInputElement | HTMLTextAreaElement;
export type Field = TextField | HTMLElement;

const TYPED = new Set(["text", "search", "url", "email", "tel", "password", "number"]);
const isPlain = (field: Field): field is TextField =>
  field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement;
const isAddress = (field: Field): field is HTMLInputElement =>
  field instanceof HTMLInputElement && field.hasAttribute("data-zephium-address");

/** The field a press landed in, or null where there is nothing to edit. */
export function fieldAt(target: Element): Field | null {
  const plain = target.closest("input, textarea");
  if (plain instanceof HTMLInputElement) return TYPED.has(plain.type) ? usable(plain) : null;
  if (plain instanceof HTMLTextAreaElement) return usable(plain);
  if (!(target instanceof HTMLElement) || !target.isContentEditable) return null;
  let host = target;
  while (host.parentElement?.isContentEditable) host = host.parentElement;
  return host;
}
const usable = (field: TextField) => (field.disabled ? null : field);

/** Words a person may copy, selected where the press landed. */
export function wordsAt(target: Element): boolean {
  const host = target.closest("[data-selectable]");
  const selection = window.getSelection();
  return !!host && !!selection && !selection.isCollapsed && host.contains(selection.anchorNode);
}

function isSelected(field: Field): boolean {
  if (isPlain(field) && field.selectionStart !== null)
    return field.selectionStart !== field.selectionEnd;
  return (window.getSelection()?.toString() ?? "") !== "";
}

const item = (
  id: string,
  label: string,
  icon: typeof Copy01Icon,
  enabled: boolean,
  hint?: string,
): MenuEntry => ({ kind: "item", id, label, icon, disabled: !enabled, ...(hint ? { hint } : {}) });

export const wordEntries = (): MenuEntry[] => [
  item("copy", m.native_copy(), Copy01Icon, true, "Ctrl+C"),
];

/** Read while the field still has the keyboard, which is what the engine's
 *  own word on undoing is about. The clipboard is not looked into. */
export function fieldEntries(field: Field): MenuEntry[] {
  const plain = isPlain(field);
  const editable = !plain || !field.readOnly;
  const secret = field instanceof HTMLInputElement && field.type === "password";
  const selected = isSelected(field);
  const filled = (plain ? field.value : (field.textContent ?? "")) !== "";
  // A rich editor keeps its own history, which the engine knows nothing of.
  const can = (step: "undo" | "redo") => editable && (!plain || document.queryCommandEnabled(step));
  const address = isAddress(field);
  const row = (entry: MenuEntry, offered = true) => (offered ? [entry] : []);
  return [
    item("undo", m.native_undo(), Undo02Icon, can("undo"), "Ctrl+Z"),
    item("redo", m.native_redo(), Redo02Icon, can("redo"), "Ctrl+Y"),
    { kind: "separator" },
    item("cut", m.native_cut(), ScissorIcon, editable && selected && !secret, "Ctrl+X"),
    item("copy", m.native_copy(), Copy01Icon, selected && !secret, "Ctrl+C"),
    item("paste", m.native_paste(), ClipboardPasteIcon, editable, "Ctrl+V"),
    ...row(item("go", m.field_menu_paste_go(), LinkSquare02Icon, editable), address),
    item("delete", m.native_delete(), Delete02Icon, editable && selected),
    { kind: "separator" },
    item("selectAll", m.native_select_all(), TextSelectionIcon, filled, "Ctrl+A"),
    ...row({ kind: "separator" }, address),
    ...row(item("settings", m.field_menu_search_settings(), Settings02Icon, true), address),
  ];
}

/** Told first to what edits its own document; true if it took the step. */
const taken = (field: Field, event: Event) => !isPlain(field) && !field.dispatchEvent(event);
const asked = (inputType: string) =>
  new InputEvent("beforeinput", { inputType, bubbles: true, cancelable: true });

/** The clipboard's text in place of the selection, as one step to undo. */
async function paste(field: Field, go: boolean) {
  const text = await commands.clipboardText().catch(() => null);
  if (!text || document.activeElement !== field) return;
  if (go) {
    if (text.trim() === "") return;
    document.execCommand("selectAll");
  }
  const clipboardData = new DataTransfer();
  clipboardData.setData("text/plain", text);
  if (taken(field, new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true })))
    return;
  document.execCommand("insertText", false, text);
  // The same way Enter goes: whatever is wrong with an address, it says so.
  if (go && isPlain(field)) field.form?.requestSubmit();
}

/** Runs a row for `field`, which has the keyboard and its selection back. */
export function act(id: string, field: Field | null) {
  switch (id) {
    case "undo":
    case "redo":
      if (field && taken(field, asked(id === "undo" ? "historyUndo" : "historyRedo"))) return;
      document.execCommand(id);
      return;
    case "paste":
    case "go":
      if (field) void paste(field, id === "go");
      return;
    case "cut":
    case "copy":
    case "delete":
    case "selectAll":
      document.execCommand(id);
  }
}
