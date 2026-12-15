/**
 * The menu native asks chrome to draw for the interface itself: a tab's, a
 * bookmark's, the sidebar's. Native holds its commands and what it was opened
 * for; here there is only the list, and the number and row that go back.
 * While this is not listening, or has given up, native opens its own.
 */
import { commands, type ChromeMenuView } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";

/** Native's numbers start after this one. */
const ANY = 0;

type Shown = ChromeMenuView & { request: number };

let shown = $state.raw<Shown | null>(null);
/** The last request native ended: word of that can overtake the menu itself. */
let ended = 0;
/** Counts native's word that any menu is over, one chrome opened itself too. */
let swept = $state(0);
let lifecycle = 0;
let initializing: Promise<void> | null = null;
let unlisten: (() => void) | null = null;

export const current = () => shown;
export const sweeps = () => swept;

export function init(): Promise<void> {
  if (initializing) return initializing;
  const generation = ++lifecycle;
  initializing = events.chromeMenu
    .listen(({ payload: { request, menu } }) => {
      if (generation !== lifecycle) return;
      if (menu) {
        if (request > ended) shown = { ...menu, request };
        return;
      }
      if (request === ANY) swept += 1;
      ended = Math.max(ended, request);
      if (shown?.request === request) shown = null;
    })
    .then(async (stop) => {
      if (generation !== lifecycle) {
        stop();
        return;
      }
      unlisten = stop;
      // Only now can a menu that native hands over be seen.
      await commands.chromeMenuHost(true);
    });
  return initializing;
}

/** Nothing here draws menus any more. One still unanswered opens natively, so
 *  a menu that is merely being put away is closed before this. */
export function dispose() {
  if (initializing) void commands.chromeMenuHost(false).catch(() => {});
  lifecycle += 1;
  initializing = null;
  unlisten?.();
  unlisten = null;
  shown = null;
}

function answer(request: number, row: number | null) {
  if (shown?.request !== request) return;
  // The panel goes at once; whether the command ran is native's to know.
  shown = null;
  void commands.chromeMenuAnswer(request, row).catch(() => {});
}

/** Runs the row with this number in the list native sent. */
export const choose = (request: number, row: number) => answer(request, row);

/** Closes the menu without a choice. */
export const close = (request: number) => answer(request, null);
