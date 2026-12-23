import { SvelteMap } from "svelte/reactivity";
import {
  commands,
  type PagePasswordAction,
  type PagePasswordReply,
  type PagePasswordsChanged,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";

type Card = "offer" | "fill";

/** Tabs whose saved passwords have something to say. Native sends no account
 *  and no site here; the card asks for those when it is on screen. */
const pages = new SvelteMap<string, Omit<PagePasswordsChanged, "tab">>();
/** The tab a person asked to fill in. */
let asked = $state<string | null>(null);
/** The tab whose answer is still on screen, after native let its offer go. */
let answering = $state<string | null>(null);
let lifecycle = 0;
let initializing: Promise<void> | null = null;
let unlisten: (() => void) | null = null;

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

export function toggle(tab: string) {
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
  initializing = events.pagePasswordsChanged
    .listen(({ payload: { tab, ready, offer } }) => {
      if (generation !== lifecycle) return;
      if (ready || offer) pages.set(tab, { ready, offer });
      else pages.delete(tab);
      if (!ready && asked === tab) asked = null;
    })
    .then((stop) => {
      if (generation === lifecycle) unlisten = stop;
      else stop();
    });
  return initializing;
}

export function dispose() {
  lifecycle += 1;
  initializing = null;
  unlisten?.();
  unlisten = null;
  pages.clear();
  asked = null;
  answering = null;
}
