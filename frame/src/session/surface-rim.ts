import { commands } from "$shared/ipc/bindings";
import { IS_WINDOWS } from "$shared/platform";

/** Windows cuts a surface over the page with a region, which has no
 *  anti-aliasing. So native draws a smooth rim round the card, just outside
 *  what it cuts, and the card draws the same rim inside its own edge. */
let sent: number | null = null;
let shown: HTMLElement | null = null;
let watching = false;
const recuts: (() => void)[] = [];

const CARD = "[data-surface], .ui-menu";

/** Marks the card `surface` shows with its rim and returns its corner radius. */
export function rim(surface: HTMLElement): number {
  if (typeof Element === "undefined" || !(surface instanceof Element)) return 0;
  const card = surface.matches(CARD)
    ? surface
    : (surface.querySelector<HTMLElement>(CARD) ?? surface);
  if (IS_WINDOWS) {
    card.setAttribute("data-rim", "");
    sayRim(card);
  }
  return Math.round(Number.parseFloat(getComputedStyle(card).borderTopLeftRadius) || 0);
}

/** Native paints the rim only as it cuts, so a new colour needs the cut again. */
export function onRimChange(recut: () => void) {
  recuts.push(recut);
}

/** Tells native the rim's colour, as `card` draws it, when the theme changed it. */
export function sayRim(card: HTMLElement) {
  shown = card;
  watch();
  const colour = packed(getComputedStyle(card).outlineColor);
  if (colour === null || colour === sent) return false;
  sent = colour;
  void commands.surfaceRimSet(colour).catch(() => {
    sent = null;
  });
  return true;
}

/** A theme changes under an open card without moving it. */
function watch() {
  if (watching || typeof MutationObserver === "undefined") return;
  watching = true;
  new MutationObserver(() => {
    if (shown?.isConnected && sayRim(shown)) recuts.forEach((recut) => recut());
  }).observe(document.documentElement, { attributes: true });
}

/** A computed colour as 0xRRGGBB: `rgb()` or `color(srgb …)`. */
function packed(colour: string): number | null {
  const scale = colour.startsWith("color(srgb") ? 255 : colour.startsWith("rgb") ? 1 : 0;
  const parts = colour.match(/[\d.]+/g)?.map(Number) ?? [];
  if (!scale || parts.length < 3) return null;
  return parts
    .slice(0, 3)
    .reduce((all, part) => all * 256 + Math.min(255, Math.round(part * scale)), 0);
}
