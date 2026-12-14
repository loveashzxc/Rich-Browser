/**
 * What the sidebar says about updates. The acknowledgements are kept apart
 * from preferences on purpose: resetting settings must not bring a dismissed
 * notice back.
 */
import { commands } from "$shared/ipc/bindings";
import { runtime } from "$domain/runtime";
import { selectNotices, type Notices } from "./select";

const SECURITY = "notice.security-dismissed";

let version = $state<string | null>(null);
let securityDismissed = $state<string | null>(null);
/** Only this launch: the notice is about what happened as it started. */
let sessionDismissed = $state(false);
/** Only this launch: a later launch says it again while the data is still there. */
let cleanupDismissed = $state(false);
let generation = 0;
let started = false;

export const current = (): Notices =>
  selectNotices({
    version,
    securityDismissed,
    advisories: runtime.status().security_advisories,
    sessionSetAside: runtime.status().session_set_aside && !sessionDismissed,
    cleanupDismissed,
    restart: runtime.status().restart_required ? (runtime.status().restart_reason ?? null) : null,
    restarting: runtime.pendingRelaunch(),
  });

export function dismissSession() {
  sessionDismissed = true;
}

export function dismissCleanup() {
  cleanupDismissed = true;
}

function remember(key: string, value: string) {
  // A write that did not land only means the notice is shown again next launch.
  void commands.settingSet(key, value).catch(() => {});
}

async function read(key: string): Promise<string | null> {
  try {
    return (await commands.settingGet(key)) ?? "";
  } catch {
    return null;
  }
}

/** Reads the running version and what was already acknowledged. */
export async function init(): Promise<void> {
  if (started) return;
  started = true;
  const at = ++generation;
  const [about, storedSecurity] = await Promise.all([
    commands.aboutInfo().catch(() => null),
    read(SECURITY),
  ]);
  if (at !== generation || !about) return;
  version = about.version;
  securityDismissed = storedSecurity;
}

export function dispose() {
  started = false;
  generation += 1;
  version = securityDismissed = null;
}

export function dismissSecurity() {
  if (version === null) return;
  securityDismissed = version;
  remember(SECURITY, version);
}
