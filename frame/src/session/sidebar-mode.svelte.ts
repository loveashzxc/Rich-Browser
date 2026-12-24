import { commands } from "$shared/ipc/bindings";
import { settle } from "$domain/operations";
import { observe } from "$shared/lib/observe";

/** Compact is the rail of marks: Work, Tasks and tools put the column into
 *  it, and a person picks it by dragging the column narrow. */
export type SidebarMode = "default" | "compact" | "hidden";

/** What the toggle puts the column into. */
const PUT_AWAY: SidebarMode = "hidden";

/** The compact rail's width: the density unit plus its 17px of margins.
 *  Native admits it as a real sidebar width, not a mode flag. */
export function compactWidth(): number {
  if (typeof document === "undefined") return 49;
  const unit = Number.parseFloat(
    getComputedStyle(document.documentElement).getPropertyValue("--u"),
  );
  return Number.isFinite(unit) && unit > 0 ? Math.round(unit) + 17 : 49;
}
export const MIN_EXPANDED_WIDTH = 180;
export const MAX_EXPANDED_WIDTH = 460;

/** The expanded column's default width before a stored choice arrives:
 *  the Folio rail's clamp, 17vw between 196px and 282px. A persisted
 *  width always wins over this default when it is restored. */
function defaultExpandedWidth(): number {
  if (typeof window === "undefined") return 240;
  const viewport = window.innerWidth;
  if (!Number.isFinite(viewport) || viewport <= 0) return 240;
  return Math.round(Math.min(282, Math.max(196, viewport * 0.17)));
}

/**
 * A drag narrower than the narrowest full column lands on the rail, and only
 * one pulled almost to the window's edge puts the column away. Nothing settles
 * between the shapes.
 */
export const SNAP_THRESHOLD = 24;

const MODE_SETTING = "sidebar.mode";
const WIDTH_SETTING = "sidebar.width";
/** The shape a put-away column comes back to, kept for the next start. */
const SHOWN_SETTING = "sidebar.shown";

let mode = $state.raw<SidebarMode>("default");
let desiredMode: SidebarMode = "default";
let expandedWidth = $state.raw(defaultExpandedWidth());
let drag = $state.raw<{ expanded: number; live: boolean } | null>(null);
let resizeSettlement = $state(0);
// One ordering counter, seeded above every earlier owner: an earlier
// document, and an earlier copy of this module in the same document, which a
// module reloaded in place leaves behind with native still holding its count.
let resizeRevision = $state(Math.trunc((performance.timeOrigin + performance.now()) * 1024));
export const sidebarResizeRevision = () => resizeRevision;
export function claimSidebarResizeOwner() {
  return ++resizeRevision;
}
export const sidebarResizeActive = () => drag !== null;
export const sidebarResizeSettlement = () => resizeSettlement;

export const sidebarMode = () => mode;
/** The top bar layout has no rail, and neither do Settings' sections, which
 *  are words: both take the full column whatever was chosen. */
export const isCompact = () => mode === "compact" && !layoutHoldsAway && !railBarred;

let railBarred = $state.raw(false);
export function barRail(value: boolean) {
  if (value === railBarred) return;
  railBarred = value;
  if (mode === "compact") publish(true);
}
export const isHidden = () => layoutHoldsAway || (mode === "hidden" && !held && !fullColumnShown());

/** The top-bar tab layout puts the column away for good while it stands: the
 *  strip carries the tabs, and the column only comes out as the card over the
 *  page. It holds no preference of its own — the shape the person chose for
 *  the sidebar returns with the vertical layout, untouched. */
let layoutHoldsAway = $state.raw(false);
export function holdLayoutAway(away: boolean, publishNow = true) {
  if (layoutHoldsAway === away) return;
  layoutHoldsAway = away;
  if (publishNow) publish(true);
}

let fullColumnHolds = $state(0);
export const fullColumnShown = () => fullColumnHolds > 0;

/** A destination that wants the column in view, the rail of Work or a tool,
 *  holds a hidden sidebar out for as long as it is shown. */
let held = $state.raw(false);
export function holdShown(value: boolean) {
  if (value === held) return;
  held = value;
  if (mode === "hidden") publish(true);
}
export const expanded = () => expandedWidth;
/** The gap between the rail and a tool's panel beside it. */
export const PANEL_GAP = 8;
let panelExtent = $state.raw(0);

export const effectiveWidth = () =>
  fullColumnShown()
    ? expandedWidth
    : panelExtent > 0
      ? compactWidth() + PANEL_GAP + panelExtent
      : isCompact()
        ? compactWidth()
        : // Hidden keeps its width: it comes back over the page at that width.
          expandedWidth;

export const hasPanel = () => panelExtent > 0;

/** A tool's panel stands beside the rail, without changing the persisted width
 *  or mode. */
export function setPanelExtent(extent: number) {
  const next = Math.max(0, Math.min(MAX_EXPANDED_WIDTH - compactWidth() - PANEL_GAP, extent));
  if (next === panelExtent) return;
  panelExtent = next;
  publish(true);
}

function clampExpanded(value: number) {
  return Math.max(MIN_EXPANDED_WIDTH, Math.min(MAX_EXPANDED_WIDTH, Math.round(value)));
}

let persistedWidth: number | null = null;
let widthSaveRevision = 0;

function rememberWidth(value: number) {
  expandedWidth = value;
  if (value === persistedWidth) return;
  const revision = ++widthSaveRevision;
  // An in-flight write may replace the last confirmed width, even if it fails
  // to report back. Keep the displayed width retryable until storage confirms it.
  persistedWidth = null;
  void persistWidth(value, revision);
}

async function persistWidth(value: number, revision: number) {
  try {
    const result = await settle(commands.settingSet(WIDTH_SETTING, String(value)));
    if (result.outcome === "failed" || result.outcome === "rejected") return;
    const stored = await observe(commands.settingGet(WIDTH_SETTING), 1500);
    if (
      revision === widthSaveRevision &&
      stored.state === "received" &&
      stored.value === String(value)
    )
      persistedWidth = value;
  } catch {
    // A transport or readback failure leaves this width eligible for retry.
  }
}

/** Resolves a raw drag width to whichever designed shape it lands in. */
export function resolveDragWidth(value: number): { mode: SidebarMode; expanded: number } {
  if (!Number.isFinite(value) || value < SNAP_THRESHOLD) {
    return { mode: PUT_AWAY, expanded: expandedWidth };
  }
  if (value < MIN_EXPANDED_WIDTH) return { mode: "compact", expanded: expandedWidth };
  return { mode: "default", expanded: clampExpanded(value) };
}

/**
 * Tells native the column's width. `travel` marks a deliberate change of
 * shape — a toggle, a snap, a tool opening — which the page slides with;
 * a drag in progress or a restored preference moves it without ceremony.
 */
function publish(travel = false) {
  resizeRevision++;
  if (drag) cancelSidebarResize();
  const width = effectiveWidth();
  void commands.sidebarSetWidth(width, travel, resizeRevision);
  void commands.sidebarSetHidden(isHidden());
}

export function applyDragWidth(value: number) {
  if (!Number.isFinite(value)) return;
  if (isHidden()) {
    const width = clampExpanded(value);
    if (drag && width === expandedWidth) return;
    if (drag) expandedWidth = width;
    else rememberWidth(width);
    void commands.sidebarSetWidth(width, false, resizeRevision);
    return;
  }
  if (drag) return;
  const next = resolveDragWidth(value);
  if (next.mode === mode && next.expanded === expandedWidth) {
    if (next.mode === "default") rememberWidth(next.expanded);
    return;
  }
  const modeChanged = next.mode !== mode;
  mode = next.mode;
  if (next.mode === "default") rememberWidth(next.expanded);
  desiredMode = mode;
  publish(modeChanged);
  if (modeChanged) save(mode);
}

export function beginSidebarResize(followColumn = false) {
  if (drag) return;
  drag = { expanded: expandedWidth, live: isHidden() || followColumn };
}

export function previewDragWidth(value: number) {
  if (!drag?.live || isHidden() || !Number.isFinite(value)) return;
  const next = clampExpanded(value);
  if (next === expandedWidth) return;
  expandedWidth = next;
  void commands.sidebarSetWidth(next, false, resizeRevision);
}

export function finishSidebarResize(value: number) {
  if (!drag) return;
  if (!Number.isFinite(value)) {
    cancelSidebarResize();
    return;
  }
  const { live, expanded } = drag;
  drag = null;
  if (live && !isHidden() && resolveDragWidth(value).mode === "hidden") {
    hideFromDrag(expanded);
    return;
  }
  adoptResizeWidth(value);
  void commands.sidebarSetWidth(effectiveWidth(), !live && !isHidden(), resizeRevision);
}

export function cancelSidebarResize() {
  const original = drag;
  drag = null;
  if (original?.live && expandedWidth !== original.expanded) {
    expandedWidth = original.expanded;
    void commands.sidebarSetWidth(expandedWidth, false, resizeRevision);
  }
}

function hideFromDrag(width: number) {
  drag = null;
  expandedWidth = clampExpanded(width);
  resizeSettlement++;
  if (mode === "hidden") publish();
  else setMode("hidden");
}

/** Native has admitted one final width; adopt its display shape without another layout command. */
export function adoptResizeWidth(value: number, revision = resizeRevision) {
  if (revision !== resizeRevision) return;
  if (!Number.isFinite(value)) return;
  drag = null;
  if (isHidden()) {
    rememberWidth(clampExpanded(value));
    resizeSettlement++;
    return;
  }
  // A fast drag overshoots the bounds; it lands on the nearest one.
  const next = resolveDragWidth(Math.max(0, Math.min(MAX_EXPANDED_WIDTH, value)));
  if (next.mode === "hidden") {
    expandedWidth = next.expanded;
    resizeSettlement++;
    setMode("hidden");
    return;
  }
  const changed = next.mode !== mode;
  mode = next.mode;
  desiredMode = mode;
  rememberWidth(next.expanded);
  resizeSettlement++;
  if (changed) save(mode);
}

let resizeListenerInstalled = false;
function installResizeListener() {
  if (resizeListenerInstalled) return;
  resizeListenerInstalled = true;
  const listen = (name: string, handle: (width: number, active: unknown) => void) =>
    window.addEventListener(name, (event) => {
      if (!(event instanceof CustomEvent) || !event.detail || typeof event.detail !== "object")
        return;
      const { width, revision, active } = event.detail;
      if (revision === resizeRevision && typeof width === "number" && Number.isFinite(width))
        handle(width, active);
    });
  listen("zephium:sidebar-resize-progress", (width, active) => {
    if (!isHidden()) return;
    if (active === true) {
      beginSidebarResize();
      expandedWidth = clampExpanded(width);
    } else if (active === false) cancelSidebarResize();
  });
  listen("zephium:sidebar-width-following", (width, active) => {
    if (isHidden() || hasPanel() || isCompact()) return;
    if (active === true) beginSidebarResize(true);
    else if (active === false && drag?.live) drag = null;
    else return;
    expandedWidth = clampExpanded(width);
  });
  listen("zephium:sidebar-width-selected", (width) => adoptResizeWidth(width));
  listen("zephium:sidebar-hide-selected", (width) => {
    if (!isHidden() && !hasPanel() && !isCompact()) hideFromDrag(width);
  });
}

// The shape this column last saved, until the store reports it back. Values
// arriving meanwhile are the store catching up with saves made here, not a
// change from elsewhere: adopting them would snap the column back to a shape
// it has already left. A save whose report never comes stops counting.
let saving: { mode: SidebarMode; timer: ReturnType<typeof setTimeout> } | null = null;

function save(next: SidebarMode) {
  if (saving) clearTimeout(saving.timer);
  saving = { mode: next, timer: setTimeout(() => (saving = null), 2000) };
  void commands.settingSet(MODE_SETTING, next);
}

/** A stored preference reached this column: from here, or from elsewhere. */
export function adoptMode(next: SidebarMode) {
  if (saving) {
    if (next === saving.mode) {
      clearTimeout(saving.timer);
      saving = null;
    }
    return;
  }
  cancelSidebarResize();
  if (next === mode) return;
  mode = next;
  desiredMode = next;
  publish();
}

export function setMode(next: SidebarMode) {
  cancelSidebarResize();
  if (next === mode) return;
  mode = next;
  desiredMode = next;
  publish(true);
  save(next);
}

/**
 * Shows the full column for a moment without touching the preference. The
 * returned function puts the rail back, unless a shape was chosen meanwhile.
 */
export function expandBriefly({ fullColumn = false }: { fullColumn?: boolean } = {}): () => void {
  cancelSidebarResize();
  // A chooser needs the browser list even beside a mounted tool panel.
  if (fullColumn) {
    if (++fullColumnHolds === 1) publish(true);
    let released = false;
    return () => {
      if (released) return;
      released = true;
      if (--fullColumnHolds === 0) publish(true);
    };
  }
  const away = mode;
  if (away === "default") return () => {};
  mode = "default";
  publish(true);
  return () => {
    if (mode !== "default" || desiredMode !== away) return;
    cancelSidebarResize();
    mode = away;
    publish(true);
  };
}

/** The shape the toggle brings a put-away column back to. */
let shownShape: SidebarMode = "default";
export function toggleMode() {
  cancelSidebarResize();
  if (desiredMode === PUT_AWAY) desiredMode = shownShape;
  else {
    shownShape = desiredMode;
    desiredMode = PUT_AWAY;
    void commands.settingSet(SHOWN_SETTING, shownShape);
  }
  setMode(desiredMode);
}

/**
 * Adopts the persisted mode and expanded width. The width is published afterwards so native
 * layout matches the restored shape on the first paint rather than after the
 * first interaction.
 */
export async function init(): Promise<void> {
  installResizeListener();
  try {
    const [stored, width, shown] = await Promise.all([
      commands.settingGet(MODE_SETTING).catch(() => null),
      commands.settingGet(WIDTH_SETTING).catch(() => null),
      commands.settingGet(SHOWN_SETTING).catch(() => null),
    ]);
    if (shown === "compact") shownShape = shown;
    const restored = Number(width);
    if (
      Number.isInteger(restored) &&
      restored >= MIN_EXPANDED_WIDTH &&
      restored <= MAX_EXPANDED_WIDTH &&
      String(restored) === width
    ) {
      expandedWidth = restored;
      persistedWidth = restored;
    }
    if (stored === "compact" || stored === "hidden") {
      mode = stored;
      desiredMode = mode;
    }
  } catch {
    // A missing or unreadable preference is not a startup failure; the
    // default shape is always valid.
  }
  publish();
}
