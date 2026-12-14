import { keymap } from "$domain/keymap";
import { acceleratorKeys } from "$shared/lib/accelerator";

/** The keys that select the space at `index`, as the menu bar shows them. */
export function spaceKeys(index: number): string | null {
  const accelerator = keymap
    .all()
    .find((entry) => entry.id === `space.select.${index + 1}`)?.accelerator;
  return accelerator ? acceleratorKeys(accelerator, false).join("+") : null;
}
