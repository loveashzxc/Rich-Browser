/** Where the new tab's picture lies in the window: the page's left edge, top
 *  and height, and the picture's offset and height within it. The window's glass
 *  beside the page takes its light from the picture there. Kept after the new
 *  tab goes, so the light fades out where it stood: nothing places a sky
 *  anymore, so the placement stays empty. */
type SkyPlacement = {
  left: number;
  top: number;
  height: number;
  y: number;
  h: number;
};

export const skyPlacement = (): SkyPlacement | null => null;
