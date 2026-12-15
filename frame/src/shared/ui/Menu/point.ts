export type MenuPoint = { x: number; y: number };
type Size = { width: number; height: number };

/** How close a menu may come to the window's edge. */
export const MENU_EDGE = 8;

const within = (at: number, size: number, room: number) =>
  Math.max(MENU_EDGE, Math.min(at, room - size - MENU_EDGE));

function beside(at: number, size: number, room: number) {
  const fits = at + size + MENU_EDGE <= room;
  const other = at - size;
  return within(!fits && other >= MENU_EDGE ? other : at, size, room);
}

/** Where a menu opened at `point` stands: below and after the pointer, on its
 *  other side where the window ends, and never past an edge. */
export function placeAtPoint(point: MenuPoint, size: Size, room: Size): MenuPoint {
  return {
    x: Math.round(beside(point.x, size.width, room.width)),
    y: Math.round(beside(point.y, size.height, room.height)),
  };
}

/** A menu that grew stays where it opened, as far as the window allows. */
export function keepInWindow(placed: MenuPoint, size: Size, room: Size): MenuPoint {
  return {
    x: Math.round(within(placed.x, size.width, room.width)),
    y: Math.round(within(placed.y, size.height, room.height)),
  };
}
