/**
 * The menu native asks chrome to draw over a page. Native holds the page's
 * own request and its commands; here there is only the list, and the number
 * and row that go back. While this is not listening, or has given up, a page
 * shows the engine's own menu.
 */
import { commands, type PageMenuView } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";

let shown = $state.raw<PageMenuView | null>(null);
let lifecycle = 0;
let initializing: Promise<void> | null = null;
let unlisten: (() => void) | null = null;

export const current = () => shown;

export function init(): Promise<void> {
  if (initializing) return initializing;
  const generation = ++lifecycle;
  initializing = events.pageMenu
    .listen((event) => {
      if (generation === lifecycle) shown = event.payload;
    })
    .then(async (stop) => {
      if (generation !== lifecycle) {
        stop();
        return;
      }
      unlisten = stop;
      // Only now can a menu that native hands over be seen.
      await commands.pageMenuHost(true);
    });
  return initializing;
}

export function dispose() {
  if (initializing) void commands.pageMenuHost(false).catch(() => {});
  lifecycle += 1;
  initializing = null;
  unlisten?.();
  unlisten = null;
  shown = null;
}

function answer(request: number, row: number | null, refocus: boolean) {
  if (shown?.request !== request) return;
  // The panel goes at once; whether the command ran is native's to know.
  shown = null;
  void commands.pageMenuAnswer(request, row, refocus).catch(() => {});
}

/** Runs the row with this number in the list native sent. */
export const choose = (request: number, row: number) => answer(request, row, true);

/** Closes the menu without a choice. `refocus` gives the page its keyboard. */
export const close = (request: number, refocus: boolean) => answer(request, null, refocus);
