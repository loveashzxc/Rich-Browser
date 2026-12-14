import type { RuntimeRestartReason, RuntimeSecurityAdvisory } from "$shared/ipc/bindings";
import { compareVersions, systemUpdateTarget, type SystemUpdateTarget } from "$domain/updates";

export type UpdatePill = { kind: "restart"; reason: RuntimeRestartReason; pending: boolean };
/** A notice to read once. */
export type UpdateCard =
  { kind: "session" } | { kind: "cleanup" } | { kind: "security"; target: SystemUpdateTarget };

export type NoticeFacts = {
  /** The running version; null until native has said. */
  version: string | null;
  /** The stored acknowledgements; null until read, "" when never written. */
  securityDismissed: string | null;
  advisories: readonly RuntimeSecurityAdvisory[];
  /** The saved session could not be restored this launch, and was not yet dismissed. */
  sessionSetAside: boolean;
  /** Earlier runtime data waits for a reboot, and was not yet dismissed this launch. */
  cleanupDismissed: boolean;
  /** Why the runtime waits on a restart; null while it does not. */
  restart: RuntimeRestartReason | null;
  restarting: boolean;
};

export type Notices = { pill: UpdatePill | null; card: UpdateCard | null };

function securityDue(dismissed: string, version: string) {
  if (dismissed === "") return true;
  const order = compareVersions(dismissed, version);
  return order === null ? dismissed !== version : order < 0;
}

export function selectNotices(facts: NoticeFacts): Notices {
  // Lost tabs matter more than any update, and in every build.
  const session: UpdateCard | null = facts.sessionSetAside ? { kind: "session" } : null;
  // Data a failed quit left behind is a privacy fact, also in every build.
  const cleanup: UpdateCard | null =
    !facts.cleanupDismissed && facts.advisories.some(({ kind }) => kind === "cleanup_overdue")
      ? { kind: "cleanup" }
      : null;
  const first = session ?? cleanup;
  const pill: UpdatePill | null = facts.restart
    ? { kind: "restart", reason: facts.restart, pending: facts.restarting }
    : null;
  if (first) return { pill, card: first };
  const { version, securityDismissed } = facts;
  if (version === null) return { pill, card: null };
  const target = systemUpdateTarget(facts.advisories);
  if (target !== null && securityDismissed !== null && securityDue(securityDismissed, version))
    return { pill, card: { kind: "security", target } };
  return { pill, card: null };
}
