import { preferences } from "$domain/preferences";
import { commands, type OperationAdmission, type SearchContext } from "$shared/ipc/bindings";
import { events } from "$shared/ipc/native-events";
import { createSearchController, type SearchSnapshot } from "./search-controller";
import { resultIdentity, resultSection } from "./search-model";
import type { SurfaceRow } from "./search-surface.svelte";

/** The address field's own search: one native session over the tab in front,
 *  for as long as the list is wanted. It only ever offers. What is typed is
 *  the field's, Enter included, until the person aims at a row with the
 *  arrows; nothing is completed and nothing is selected for them. */
export function createAddressSuggestions(options: {
  /** The tab the field stands over, or null in a window without one. */
  tab: string | null;
  /** A row was sent; the field follows the operation as it does Enter's. */
  onrun: (admission: Promise<OperationAdmission>) => void;
}) {
  let query = $state("");
  let snapshot = $state.raw<SearchSnapshot | null>(null);
  /** The row the arrows stand on: the only one Enter opens. */
  let aimed = $state<string | null>(null);
  /** The row under the pointer, which is lit and no more than that. */
  let hovered = $state<string | null>(null);
  /** A row chosen while a newer query was still being answered. */
  let queued: string | null = null;

  let disposed = false;
  let spent = false;
  let controller: ReturnType<typeof createSearchController> | undefined;
  /** The last request native was given, which is what there is to cancel. */
  let sent: SearchContext | null = null;

  const rows = $derived<SurfaceRow[]>(
    (snapshot?.results ?? []).map((result) => ({
      id: resultIdentity(result),
      // The row for what was typed reads the field as it is now, rather than
      // a key behind it.
      title:
        result.kind === "search" && result.title === snapshot?.answered.trim() && query.trim()
          ? query.trim()
          : result.title,
      section: resultSection(result),
      result,
      tool: null,
      icon: null,
    })),
  );
  const at = (id: string | null) => (id === null ? -1 : rows.findIndex((row) => row.id === id));

  function run(id: string) {
    const row = rows.find((candidate) => candidate.id === id);
    const context = controller?.context();
    if (!row?.result || spent) return;
    if (!snapshot?.settled || !context) {
      queued = id;
      return;
    }
    spent = true;
    options.onrun(commands.addressRun(row.result.action, context));
  }

  async function bind() {
    const owner = await commands.addressSearchContext(options.tab).catch(() => null);
    if (disposed || !owner) return;
    controller = createSearchController({
      owner,
      shortcuts: preferences.searchShortcuts,
      emptyQuery: "skip",
      send: (value, request_id) => {
        sent = { ...owner, request_id };
        return commands.addressSearch(value, sent);
      },
      update: (next) => {
        snapshot = next;
        const chosen = next.settled ? queued : null;
        if (chosen === null) return;
        queued = null;
        run(chosen);
      },
    });
    if (query) controller.change(query);
  }

  return {
    /** Called from the list's `onMount`; returns its teardown. */
    mount() {
      const listener = events.searchChanged.listen((event) => controller?.receive(event.payload));
      void listener.then(() => (disposed ? undefined : bind())).catch(() => {});
      return () => {
        disposed = true;
        controller?.dispose();
        // Native ends the session of a row it was sent by itself.
        if (sent && !spent) void commands.addressCancel(sent).catch(() => {});
        void listener.then((stop) => stop()).catch(() => {});
      };
    },
    change(value: string) {
      if (value === query) return;
      query = value;
      aimed = null;
      hovered = null;
      queued = null;
      controller?.change(value);
    },
    /** Steps through the rows, and off the first one back to the field. */
    move(offset: 1 | -1) {
      const from = at(hovered ?? aimed);
      const next = from < 0 && offset < 0 ? rows.length - 1 : from + offset;
      hovered = null;
      aimed = rows[Math.min(next, rows.length - 1)]?.id ?? null;
    },
    /** Opens the row the arrows stand on; false leaves Enter to the field. */
    submit(): boolean {
      if (hovered !== null || at(aimed) < 0) return false;
      run(aimed!);
      return true;
    },
    run,
    hover(id: string | null) {
      hovered = id;
      if (id !== null) aimed = null;
    },
    get rows() {
      return rows;
    },
    get answered() {
      return snapshot?.answered ?? "";
    },
    get pending() {
      return snapshot?.pending ?? true;
    },
    get lit() {
      return hovered ?? aimed;
    },
    get active() {
      return at(aimed);
    },
  };
}
