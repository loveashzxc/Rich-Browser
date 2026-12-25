/**
 * The Rich account. Rust owns the sign-in, the key and the copies; this mirrors
 * what it says and sends intents. Nothing here is loaded before it is shown.
 */
import {
  commands,
  type AccountAction,
  type AccountReply,
  type AccountTrouble,
  type AccountView,
} from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { surface } from "$domain/surface";

let view = $state.raw<AccountView | null>(null);
let listening: Promise<unknown> | null = null;
let revision = 0;
/** A sign-in started from the settings goes back there when Google is done. */
let returning = false;

export const current = () => view;

function accept(next: AccountView) {
  revision += 1;
  const waited = view?.step.kind === "waiting";
  view = next;
  if (returning && waited && next.step.kind !== "waiting") {
    returning = false;
    void surface.open("settings");
  }
}

export async function call(action: AccountAction): Promise<AccountReply | null> {
  const before = revision;
  let reply: AccountReply | null = null;
  try {
    const result = await commands.accountCall(action);
    if (result.status === "ok") reply = result.data;
  } catch {
    // No answer: the caller says it did not work.
  }
  // An event that arrived meanwhile is newer than this snapshot.
  if (reply?.kind === "view" && before === revision) accept(reply.view);
  return reply;
}

/** Listens for the rest of the window's life; safe to call again. */
export async function watch() {
  listening ??= events.accountChanged.listen(({ payload }) => accept(payload));
  await listening;
  await call({ kind: "show" });
}

export async function signIn(options: { external: boolean; back: boolean }) {
  returning = options.back && !options.external;
  return call({ kind: "sign_in", external: options.external });
}

export function stopReturning() {
  returning = false;
}

export const troubleOf = (reply: AccountReply | null): AccountTrouble | null =>
  reply === null ? "failed" : reply.kind === "refused" ? reply.trouble : null;
