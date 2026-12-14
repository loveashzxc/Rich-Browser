import * as m from "$shared/i18n/messages";
import { acceleratorKeys } from "$shared/lib/accelerator";

export function shortcutHint(accelerator: string): string {
  return acceleratorKeys(accelerator, false).join("+");
}

export function deleteShortcut(event: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey">): boolean {
  return (event.key === "Backspace" || event.key === "Delete") && event.ctrlKey;
}

/** The file manager's own name for showing a file in its folder. */
export function revealLabel(): string {
  return m.note_reveal_explorer();
}
