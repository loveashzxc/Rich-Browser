import { events } from "$shared/ipc/native-events";

/** Native pages are separate WebViews: their pointer cannot bubble to the frame. */
export function onNativePageClick(clear: () => void): () => void {
  let stop: (() => void) | null = null;
  let alive = true;
  void events.uiCommand
    .listen(({ payload }) => {
      if (alive && payload === "tab.selection.pageClick") clear();
    })
    .then((listener) => {
      if (alive) stop = listener;
      else listener();
    });
  return () => {
    alive = false;
    stop?.();
  };
}
export type TabSelectionState = {
  readonly ids: readonly string[];
  readonly anchor: string | null;
};

export const emptySelection = (): TabSelectionState => ({ ids: [], anchor: null });

export function isSelectionModifier(
  event: Pick<MouseEvent, "metaKey" | "ctrlKey" | "shiftKey">,
  mac: boolean,
): boolean {
  return event.shiftKey || (mac ? event.metaKey : event.ctrlKey);
}

/** Alt-click never borrows Ctrl, Shift or Meta gestures. */
export function isSplitClick(event: MouseEvent): boolean {
  return (
    event.button === 0 &&
    event.altKey &&
    !event.getModifierState("AltGraph") &&
    !event.ctrlKey &&
    !event.shiftKey &&
    !event.metaKey
  );
}

/** Menus and the selection toolbar own their click until dispatch.
 *  Normal tab buttons set the anchor themselves before activation. */
export function clearsSelectionOnClick(event: MouseEvent): boolean {
  return (
    event.button === 0 &&
    event.detail > 0 && // Keyboard activation is not a left mouse click.
    !event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    !event.shiftKey &&
    !event
      .composedPath()
      .some(
        (element) =>
          element instanceof Element &&
          element.matches(".ui-menu-point, [data-tab-selection-controls], .tab-open"),
      )
  );
}

export function isSelectAllTabs(event: KeyboardEvent): boolean {
  return (
    !event.defaultPrevented &&
    !event.isComposing &&
    !event.altKey &&
    !event.shiftKey &&
    event.ctrlKey &&
    !event.metaKey &&
    event.key.toLowerCase() === "a" &&
    event.target instanceof Element &&
    event.target.closest(".tab-open") !== null
  );
}

export function plainSelection(id: string): TabSelectionState {
  return { ids: [], anchor: id };
}

export function toggleSelection(
  state: TabSelectionState,
  id: string,
  active: string | null,
): TabSelectionState {
  const ids = new Set(state.ids);
  if (ids.size === 0 && active !== null) ids.add(active);
  if (ids.has(id)) ids.delete(id);
  else ids.add(id);
  return { ids: [...ids], anchor: id };
}

export function rangeSelection(
  state: TabSelectionState,
  id: string,
  active: string | null,
  order: readonly string[],
): TabSelectionState {
  const end = order.indexOf(id);
  if (end === -1) return state;
  // A hidden anchor cannot define the displayed range.
  const anchor = [state.anchor, active, id].find(
    (value) => value !== null && order.includes(value),
  )!;
  const start = order.indexOf(anchor);
  return {
    ids: order.slice(Math.min(start, end), Math.max(start, end) + 1),
    anchor,
  };
}

export function pruneSelection(
  state: TabSelectionState,
  available: ReadonlySet<string>,
): TabSelectionState {
  const ids = state.ids.filter((id) => available.has(id));
  const anchor = state.anchor !== null && available.has(state.anchor) ? state.anchor : null;
  return ids.length === state.ids.length && anchor === state.anchor ? state : { ids, anchor };
}
