/** What to say when something the person asked for did not happen. */
import * as m from "$shared/i18n/messages";
import type { AccountTrouble } from "$shared/ipc/bindings";

export function say(trouble: AccountTrouble): string {
  switch (trouble) {
    case "offline":
      return m.account_offline();
    case "no_access":
      return m.account_no_access();
    case "full":
      return m.account_full_text_first();
    case "busy":
      return m.account_busy();
    case "cancelled":
      return m.account_cancelled();
    case "wrong_password":
      return m.account_wrong_password();
    case "wrong_code":
      return m.account_wrong_code();
    case "mistyped_code":
      return m.account_mistyped();
    case "damaged":
      return m.account_damaged();
    case "newer":
      return m.account_newer();
    case "key_gone":
      return m.account_key_gone();
    case "too_large":
      return m.account_too_large();
    case "unreadable":
      return m.account_unreadable();
    case "passwords":
      return m.account_passwords_closed();
    case "unavailable":
      return m.account_unavailable();
    default:
      return m.account_failed();
  }
}
