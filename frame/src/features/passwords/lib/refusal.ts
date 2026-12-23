import * as m from "$shared/i18n/messages";
import type { PasswordRefusal } from "$shared/ipc/bindings";

const messages: Record<PasswordRefusal, () => string> = {
  cancelled: m.vault_refused_cancelled,
  denied: m.vault_refused_denied,
  unavailable: m.vault_refused_unavailable,
  busy: m.vault_refused_busy,
  changed: m.vault_refused_changed,
  exists: m.vault_refused_exists,
  invalid: m.vault_refused_invalid,
  not_written: m.vault_export_failed,
};

/** Why nothing happened, in words. */
export const refusal = (reason: PasswordRefusal) => messages[reason]();

/** What native gave back, or why it did not. */
export type Answer = { value: string } | { refused: string };
