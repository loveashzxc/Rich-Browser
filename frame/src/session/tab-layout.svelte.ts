import { tick } from "svelte";
import { commands } from "$shared/ipc/bindings";
import { preferences } from "$domain/preferences";
import { overlayCut, solidBeneath } from "./overlay-cut";
import { holdLayoutAway } from "./sidebar-mode.svelte";
import { onRimChange, rim } from "./surface-rim";

/** The tab layout, and the height of the chrome band it stands in.
 *
 *  The preference is the person's; this session only carries it to native
 *  geometry, the way the sidebar's width is carried. The band's height is
 *  the frame's to measure — its rows are the frame's tokens — and native
 *  tiles the content around the admitted height. So is the middle of the row
 *  the window's own buttons stand in, which native puts them on. A panel hanging from the
 *  band (the site tray, a stack) is cut over the page instead: the frame
 *  publishes the panel's rect and native stacks the chrome over the content
 *  there, so the page keeps its rect behind the panel it cannot reach. */

const isHorizontalValue = (value: string) => value !== "vertical";

export const isHorizontal = () => isHorizontalValue(preferences.value("ui.tab-layout"));

// The column starts put away in the horizontal layout, before the first
// render settles the shell: the stored choice arrives with the preferences
// read, while the default is already in the values above. Publishing waits
// for init, with the rest of the restored shape, ahead of the native reveal.
holdLayoutAway(isHorizontal(), false);

let baseHeight = 0;
let publishedHorizontal: boolean | null = null;
let publishedHeight = 0;
let publishedCentre: number | null = null;
let observer: ResizeObserver | null = null;
let band: HTMLElement | null = null;

// One panel owns the raised overlay at a time. A close from an older panel
// must not lower a newer one's cut, and nothing may leave a stale raise
// behind when its owner unmounts or the shape changes.
let waitingRequest: { owner: object; panel: HTMLElement; covered?: () => void } | null = null;
let panelOwner: object | null = null;
let panelObserver: ResizeObserver | null = null;
// A panel still loading is not drawn yet (see the shell), so the page is not
// cut under it either: that would leave a blank hole over it.
const UNREADY = '.load-state[role="status"], .tool-load-state, [data-settling]';
const UNREADY_LIMIT_MS = 1500;
let panelContent: MutationObserver | null = null;
let panelSince = 0;
let panelLimit: ReturnType<typeof setTimeout> | null = null;
let panelElement: HTMLElement | null = null;
let panelSettle: ReturnType<typeof setTimeout> | null = null;
let overlaySent: {
  x: number;
  y: number;
  width: number;
  height: number;
  cut: ReturnType<typeof overlayCut>;
  radius: number;
} | null = null;
// The cut shows the chrome, so one taken before the panel is painted is an
// empty box over the page: a panel's first cut waits for a frame with it.
let paintedPanel: HTMLElement | null = null;
let painting: number | null = null;

let ready: (() => void) | null = null;
let readyPromise: Promise<void> | null = null;

/** The band's bottom edge in window coordinates: the chrome rect native
 *  tiles the content below, padding and both rows included. */
function measure(): number {
  if (band?.isConnected) {
    const measured = Math.round(band.getBoundingClientRect().bottom);
    if (Number.isFinite(measured) && measured > 0) baseHeight = measured;
  }
  return baseHeight;
}

/** The middle of the row the window's own buttons share, in window
 *  coordinates: the tabs across the top, or else the address. Not rounded:
 *  native rounds it once, to the screen's own pixels. */
function measureCentre(): number | null {
  const row = band?.isConnected ? band.querySelector("[data-caption-row]") : null;
  if (!row) return null;
  const { top, height } = row.getBoundingClientRect();
  const centre = top + height / 2;
  return height > 0 && Number.isFinite(centre) ? centre : null;
}

function publish(animate: boolean) {
  const horizontal = isHorizontal();
  const height = Math.round(measure());
  const centre = measureCentre();
  if (
    !animate &&
    horizontal === publishedHorizontal &&
    height === publishedHeight &&
    centre === publishedCentre
  )
    return;
  publishedHorizontal = horizontal;
  publishedHeight = height;
  publishedCentre = centre;
  if (typeof document !== "undefined")
    document.documentElement.style.setProperty("--chrome-top", `${baseHeight}px`);
  // Admission is not durable success and a refused command must not wedge the
  // next measurement behind a height this session only hoped native took.
  void commands
    .tabLayoutSet(
      horizontal,
      horizontal || !height ? Math.max(height, 56) : height,
      centre,
      animate,
    )
    .catch(() => {
      if (publishedHorizontal === horizontal && publishedHeight === height) {
        publishedHorizontal = null;
        publishedHeight = 0;
        publishedCentre = null;
      }
    });
}

/** A stored choice reached this session, from Settings or from elsewhere:
 *  put the column away or bring it back, and restate the band. Deliberate
 *  only when the shape actually changes, so the content travels with it. */
export function adopt() {
  holdLayoutAway(isHorizontal());
  if (publishedHorizontal !== null && publishedHorizontal !== isHorizontal()) {
    const request = waitingRequest;
    dropPanel();
    if (request?.panel.isConnected) showRequestPanel(request.owner, request.panel, request.covered);
    else lowerPanel();
  }
  observe();
  publish(publishedHorizontal !== null && publishedHorizontal !== isHorizontal());
}

/** Binds the measurements to the band that is on screen now. The shell calls
 *  this whenever it mounts one: the band is unmounted with the layout, and a
 *  ResizeObserver left on the retired element would never fire again. */
export function attach(element: HTMLElement) {
  if (band === element && observer) {
    measure();
    return;
  }
  detach();
  band = element;
  observeBand();
  publish(false);
  settleReady();
}

/** Releases the band the shell is taking down. Only the element that is
 *  still bound is released: a newer band may already have replaced it. */
export function detach(element?: HTMLElement) {
  if (element && band !== element) return;
  observer?.disconnect();
  observer = null;
  band = null;
  baseHeight = 0;
  dropPanel();
  lowerPanel();
}

function observe() {
  const element =
    band?.isConnected === true
      ? band
      : typeof document === "undefined"
        ? null
        : document.querySelector<HTMLElement>("[data-top-chrome]");
  if (element) attach(element);
}

function observeBand() {
  if (!band || observer) return;
  if (typeof ResizeObserver !== "undefined") {
    observer = new ResizeObserver(() => {
      publish(false);
      // A centred prompt or a panel at the far edge moves when the band widens,
      // even if its own size is unchanged, and the cut must follow it.
      measurePanel();
      settleReady();
    });
    observer.observe(band);
  }
  measure();
}

function settleReady() {
  const resolving = ready;
  ready = null;
  resolving?.();
}

/** Where the panel comes to rest, in window coordinates: where native must
 *  cut the chrome over the page for the panel to stand on it. */
function panelRect(): { x: number; y: number; width: number; height: number } | null {
  if (!panelElement?.isConnected) return null;
  const rect = panelElement.getBoundingClientRect();
  if (![rect.left, rect.top, rect.width, rect.height].every(Number.isFinite)) return null;
  if (rect.width <= 0 || rect.height <= 0) return null;
  // A panel still sliding in is cut where it will stand, not where it is this
  // frame: a cut taken mid-motion clips its edge until the next measurement.
  const [dx, dy] = slide(panelElement);
  return {
    x: Math.round(rect.left - dx),
    y: Math.round(rect.top - dy),
    width: Math.round(rect.width),
    height: Math.round(rect.height),
  };
}

/** The offset an entrance still holds, from the `translate` property. */
function slide(element: HTMLElement): [number, number] {
  if (typeof Element === "undefined" || !(element instanceof Element)) return [0, 0];
  const [x = "", y = ""] = getComputedStyle(element).translate.split(" ");
  const px = (value: string) => (value.endsWith("px") ? Number.parseFloat(value) : 0);
  return [px(x), px(y)];
}

function measurePanel() {
  if (panelOwner === null) return;
  if (panelElement?.querySelector?.(UNREADY) && performance.now() - panelSince < UNREADY_LIMIT_MS)
    return;
  if (paintedPanel !== panelElement && typeof requestAnimationFrame === "function") {
    const waiting = panelElement;
    painting ??= requestAnimationFrame(() => {
      painting = requestAnimationFrame(() => {
        painting = null;
        // Another panel may have taken over since: it waits its own frames.
        if (panelElement === waiting) paintedPanel = waiting;
        measurePanel();
      });
    });
    return;
  }
  const rect = panelRect();
  if (!rect) return;
  const cut = overlayCut(panelElement!);
  const radius = rim(panelElement!);
  if (
    overlaySent &&
    overlaySent.x === rect.x &&
    overlaySent.y === rect.y &&
    overlaySent.width === rect.width &&
    overlaySent.height === rect.height &&
    overlaySent.cut === cut &&
    overlaySent.radius === radius
  ) {
    return;
  }
  const raise = { ...rect, cut, radius };
  overlaySent = raise;
  // Admission is not durable success: a refused raise must not wedge the
  // next measurement behind a cut this session only hoped native took.
  void commands.panelOverlaySet(cut, rect.x, rect.y, rect.width, rect.height, radius).catch(() => {
    if (overlaySent === raise) overlaySent = null;
  });
}

onRimChange(() => {
  if (!overlaySent) return;
  const { cut, x, y, width, height, radius } = overlaySent;
  void commands.panelOverlaySet(cut, x, y, width, height, radius).catch(() => {});
});

function lowerPanel() {
  if (panelSettle !== null) {
    clearTimeout(panelSettle);
    panelSettle = null;
  }
  if (!overlaySent) return;
  overlaySent = null;
  void commands.panelOverlaySet("closed", 0, 0, 0, 0, 0).catch(() => {});
}

/** Raises a panel hanging from the band over the page, for as long as its
 *  owner keeps it open. The panel is measured after it has opened, not by a
 *  selector guessed from outside: there may be more than one in the frame. */
export function showRequestPanel(owner: object, panel: HTMLElement, covered?: () => void) {
  waitingRequest = { owner, panel, covered };
  if (!panelOwner || panelOwner === owner) showPanel(owner, panel);
  else cover(panel, true);
}

/** One surface at a time over the page: a request's card under another panel
 *  is not drawn until it has the place again. */
function cover(panel: HTMLElement, covered: boolean) {
  panel.toggleAttribute?.("data-covered", covered);
}

export function showPanel(owner: object, panel: HTMLElement | null) {
  if (!panel) {
    hidePanel(owner);
    return;
  }
  panelOwner = owner;
  const request = waitingRequest;
  if (request && request.owner !== owner) {
    cover(request.panel, true);
    // A card the person asked for closes rather than waits.
    request.covered?.();
  } else cover(panel, false);
  if (panelElement !== panel) {
    solidBeneath(panel);
    panelObserver?.disconnect();
    panelElement = panel;
    panelObserver =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(() => measurePanel());
    panelObserver?.observe(panel);
    watchContent(panel);
  }
  // onopen runs before the frame that places the panel; measure the panel the
  // person will see, not the one that was still inert when they asked. The
  // opening motion settles a few pixels later, past what a resize reports.
  void tick().then(() => {
    if (panelOwner === owner && panelElement === panel) measurePanel();
  });
  if (panelSettle !== null) clearTimeout(panelSettle);
  panelSettle = setTimeout(() => {
    panelSettle = null;
    if (panelOwner === owner && panelElement === panel) measurePanel();
  }, 250);
}

function watchContent(panel: HTMLElement) {
  dropContent();
  panelSince = performance.now();
  panelLimit = setTimeout(() => measurePanel(), UNREADY_LIMIT_MS);
  if (typeof MutationObserver === "undefined" || !(panel instanceof Node)) return;
  panelContent = new MutationObserver(() => measurePanel());
  panelContent.observe(panel, {
    childList: true,
    subtree: true,
    attributeFilter: ["data-settling", "role"],
  });
}

function dropContent() {
  panelContent?.disconnect();
  panelContent = null;
  if (panelLimit !== null) clearTimeout(panelLimit);
  panelLimit = null;
}

/** Lowers the cut again, if this owner still holds it. */
export function hidePanel(owner: object) {
  if (waitingRequest?.owner === owner) waitingRequest = null;
  if (panelOwner !== owner) return;
  const request = waitingRequest;
  dropPanel();
  if (request?.panel.isConnected) showRequestPanel(request.owner, request.panel, request.covered);
  else lowerPanel();
}

function dropPanel() {
  waitingRequest = null;
  panelOwner = null;
  panelObserver?.disconnect();
  panelObserver = null;
  dropContent();
  panelElement = null;
  paintedPanel = null;
  if (painting !== null) cancelAnimationFrame(painting);
  painting = null;
  if (panelSettle !== null) {
    clearTimeout(panelSettle);
    panelSettle = null;
  }
}

export function init(): Promise<void> {
  if (readyPromise) return readyPromise;
  readyPromise = (async () => {
    // The stored shape is the one worth stating first: the default in the
    // values above is not necessarily what the person chose.
    await preferences.init().catch(() => {});
    await tick();
    adopt();
    if (isHorizontal() && baseHeight <= 0 && typeof document !== "undefined") {
      await new Promise<void>((resolve) => {
        ready = resolve;
        // A frame without the band (no shell, a test) must not hold native's
        // reveal; the browser shell always mounts one before this deadline.
        setTimeout(() => {
          if (ready === resolve) settleReady();
        }, 500);
      });
    }
    await tick();
    // A band mounted without an observer callback (an unchanged height, so
    // no resize) still counts as laid out.
    settleReady();
  })();
  return readyPromise;
}

export function dispose() {
  observer?.disconnect();
  observer = null;
  band = null;
  dropPanel();
  lowerPanel();
  publishedHorizontal = null;
  publishedHeight = 0;
  publishedCentre = null;
  readyPromise = null;
  settleReady();
}
