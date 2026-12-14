import type { Rgb } from "./dither";
import type { Scene } from "./scenes";

// The printed-sky pipeline left with the new tab sky: nothing prints a
// scene anymore, so the edge light stays empty where it fades out.
type EdgeLight = { scene: Scene; bands: Rgb[] };

/** The light the last printed sky throws from its left edge, band by band down
 *  the page, for the window's glass beside it. */
export const skyEdgeLight = (): EdgeLight | null => null;
