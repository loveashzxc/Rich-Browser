import { surface as browser } from "$domain/surface";
import { events } from "$shared/ipc/native-events";
/** The six tools that draw through the tool slot; the rest are panels of
 *  their own (profile, open tabs, extensions, performance) that share the
 *  floating host but no tool view. */
export type ToolKind = "notes" | "tasks" | "time" | "history" | "downloads" | "bookmarks";
export type PanelKind = ToolKind | "openTabs" | "extensions" | "performance" | "appearance";
const TOOL_KINDS: readonly ToolKind[] = [
  "notes",
  "tasks",
  "time",
  "history",
  "downloads",
  "bookmarks",
];
let panel = $state<PanelKind | null>(null);
let queued: PanelKind | null = null;
let anchorEl: HTMLElement | null = null;
let stop: (() => void) | null = null;
let generation = 0;
let initialized = false;
let initializing: Promise<void> | null = null;
export const activePanel = () => panel;
/** The tool-slot kind behind the open panel, for the hosts that still ask. */
export const activeTool = (): ToolKind | null =>
  panel !== null && (TOOL_KINDS as readonly string[]).includes(panel) ? (panel as ToolKind) : null;
/** The button that asked for the open panel, captured while it still exists;
 *  the floating host anchors to it and returns focus to it. */
export const panelAnchor = () => anchorEl;

function captureAnchor(explicit?: HTMLElement | null): HTMLElement | null {
  if (explicit?.isConnected) return explicit;
  if (typeof document === "undefined") return null;
  const active = document.activeElement;
  return active instanceof HTMLElement && active.matches("button") ? active : null;
}

export function open(kind: PanelKind, anchor?: HTMLElement | null) {
  // A second press on the same invoker puts the panel away, as the approved
  // panels do; switching tools keeps the previous anchor (the place the
  // person came from, usually the profile button).
  if (panel === kind) {
    close();
    return;
  }
  const nextAnchor = captureAnchor(anchor) ?? (panel !== null ? anchorEl : null);
  // Work keeps the column, so a tool opens beside its canvas; any other page gives way to Browse.
  const page = browser.currentPage();
  if (kind !== "appearance" && page !== null && page !== "work") {
    queued = kind;
    anchorEl = nextAnchor;
    void browser.open(null);
    return;
  }
  panel = kind;
  anchorEl = nextAnchor;
}
export function close() {
  queued = null;
  panel = null;
  anchorEl = null;
}
async function initialize(owner: number) {
  const unsubscribe = await events.uiCommand.listen(({ payload }) => {
    if (owner !== generation) return;
    const kind = payload.slice(5);
    if (payload.startsWith("tool.") && (TOOL_KINDS as readonly string[]).includes(kind)) {
      // A tool's own shortcut closes it again (handled inside open).
      open(kind as ToolKind);
    }
    if (payload === "browser.return" && queued) {
      const next = queued;
      const from = anchorEl;
      queued = null;
      panel = null;
      open(next, from);
    }
    if (payload === "browser.return-failed") queued = null;
    if (
      [
        "browser.settings",
        "browser.history",
        "browser.downloads",
        "browser.tasks",
        "browser.notes",
        "browser.time",
      ].includes(payload)
    ) {
      panel = null;
      anchorEl = null;
      queued = null;
    }
  });
  if (owner !== generation) unsubscribe();
  else {
    stop = unsubscribe;
    initialized = true;
  }
}

export function init(): Promise<void> {
  if (initializing) return initializing;
  if (initialized) return Promise.resolve();
  const task = initialize(++generation);
  initializing = task;
  void task.then(
    () => {
      if (initializing === task) initializing = null;
    },
    () => {
      if (initializing === task) initializing = null;
    },
  );
  return task;
}

export function dispose() {
  generation++;
  initialized = false;
  initializing = null;
  queued = null;
  stop?.();
  stop = null;
  panel = null;
  anchorEl = null;
}
