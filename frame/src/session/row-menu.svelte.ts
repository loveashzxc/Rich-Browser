/** The menu of a row in one of chrome's own lists, opened by a right click or
 *  the menu key. The list says what it offers and what a choice does. */
import type { MenuEntry } from "$shared/ui/Menu";

export type RowMenu = {
  request: number;
  x: number;
  y: number;
  entries: MenuEntry[];
  onselect: (id: string) => void;
};

let shown = $state.raw<RowMenu | null>(null);
let last = 0;

export const current = () => shown;

/** Opens at the pointer, or under `row` when the keyboard asked. */
export function open(
  event: MouseEvent,
  row: Element,
  entries: MenuEntry[],
  onselect: (id: string) => void,
) {
  event.preventDefault();
  event.stopPropagation();
  const box = row.getBoundingClientRect();
  const keyboard = event.button !== 2;
  shown = {
    request: (last += 1),
    x: keyboard ? box.left + 16 : event.clientX,
    y: keyboard ? box.bottom : event.clientY,
    entries,
    onselect,
  };
}

export function close(request?: number) {
  if (request === undefined || shown?.request === request) shown = null;
}
