import { SvelteMap } from "svelte/reactivity";
import {
  commands,
  type PageArea,
  type PagePasswordAction,
  type PagePasswordField,
  type PagePasswordReply,
  type PagePasswordsChanged,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";

type Card = "offer" | "fill";

/** A field a person pressed. Native has placed it inside the tab's page. */
export type PressedField = {
  id: number;
  field: PageArea;
  page: PageArea;
  /** It wants a new password. */
  fresh: boolean;
  /** The person pressed an arrow there, to go into what hangs under it. */
  entered: { last: boolean } | null;
  /** They typed, scrolled or went elsewhere since. */
  left: boolean;
};

/** Tabs whose saved passwords have something to say. Native sends no account
 *  and no site here; the card asks for those when it is on screen. */
const pages = new SvelteMap<string, Omit<PagePasswordsChanged, "tab">>();
/** The tab a person asked to fill in. */
let asked = $state<string | null>(null);
/** The tab whose answer is still on screen, after native let its offer go. */
let answering = $state<string | null>(null);
let pressed = $state.raw<(PressedField & { tab: string }) | null>(null);
let presses = 0;
let lifecycle = 0;
let initializing: Promise<void> | null = null;
let unlisten: (() => void)[] = [];

/** Whether this tab's site can be filled from the vault. */
export const ready = (tab: string | null) => tab !== null && pages.get(tab)?.ready === true;

/** What native last said about this tab: a new value for each time it did. */
export const heard = (tab: string) => pages.get(tab);

/** What hangs over this tab, if anything. What a person asked for goes first. */
export function card(tab: string | null): Card | null {
  if (tab === null) return null;
  if (asked === tab) return "fill";
  return answering === tab || pages.get(tab)?.offer ? "offer" : null;
}

/** The field of this tab that something may hang under. A card goes first. */
export const field = (tab: string | null): PressedField | null =>
  tab !== null && pressed?.tab === tab && card(tab) === null ? pressed : null;

export function leaveField(tab: string) {
  if (pressed?.tab === tab) pressed = null;
}

const same = (a: PageArea, b: PageArea) =>
  a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;

function heardField({ tab, change }: PagePasswordField) {
  const known = pressed?.tab === tab ? pressed : null;
  if (change.kind === "pressed") {
    const { field, page, fresh } = change;
    // Pressing the same field again only moves the caret.
    const again =
      known && known.fresh === fresh && same(known.field, field) && same(known.page, page);
    const id = again ? known.id : ++presses;
    pressed = card(tab) ? null : { tab, id, field, page, fresh, entered: null, left: false };
  } else if (known) {
    pressed =
      change.kind === "enter"
        ? { ...known, entered: { last: change.last } }
        : { ...known, entered: null, left: true };
  }
}

export function toggle(tab: string) {
  leaveField(tab);
  asked = asked === tab ? null : tab;
}

/** Keeps the card up to say how saving went. */
export function answer(tab: string) {
  answering = tab;
}

export function close(tab: string) {
  if (asked === tab) asked = null;
  if (answering === tab) answering = null;
}

/** One request about the tab in front. `null` is a refusal without a reason. */
export async function request(
  tab: string,
  action: PagePasswordAction,
): Promise<PagePasswordReply | null> {
  try {
    const reply = await commands.pagePasswords(tab, action);
    return reply.status === "ok" ? reply.data : null;
  } catch {
    return null;
  }
}

export function init(): Promise<void> {
  if (initializing) return initializing;
  const generation = ++lifecycle;
  const changed = events.pagePasswordsChanged.listen(({ payload: { tab, ready, offer } }) => {
    if (generation !== lifecycle) return;
    if (offer) leaveField(tab);
    if (ready || offer) pages.set(tab, { ready, offer });
    else pages.delete(tab);
    if (!ready && asked === tab) asked = null;
  });
  const fields = events.pagePasswordField.listen(({ payload }) => {
    if (generation === lifecycle) heardField(payload);
  });
  initializing = Promise.all([changed, fields]).then((stops) => {
    if (generation === lifecycle) unlisten = stops;
    else for (const stop of stops) stop();
  });
  return initializing;
}

export function dispose() {
  lifecycle += 1;
  initializing = null;
  for (const stop of unlisten) stop();
  unlisten = [];
  pages.clear();
  pressed = null;
  asked = null;
  answering = null;
}
