import type { ItemsState, TabView } from "$shared/ipc/bindings";

export const ZERO_PROJECTION_REVISION = "00000000000000000000000000000000";

export type PresentationTab = {
  tab: TabView;
  active: string | null;
};

export function initialItemsState(): ItemsState {
  return {
    projection_revision: ZERO_PROJECTION_REVISION,
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [],
    active: null,
    split_group: null,
  };
}

/** Scope a native menu snapshot without carrying reactive collections into it. */
export function selectionMenuDetails(
  state: ItemsState,
  ids: readonly string[],
  context: { pinned: boolean; folder_actions: boolean },
) {
  const wanted = new Set(ids);
  const section = context.pinned ? "pinned" : "today";
  const eligible = state.nodes.filter(
    (node) => node.kind.type === "tab" && wanted.has(node.kind.tab_id) && node.section === section,
  );
  const web = state.tabs.filter((tab) => wanted.has(tab.id) && (tab.content ?? "web") === "web");
  const loaded = web.filter((tab) => !!tab.url);
  const webIds = new Set(web.map((tab) => tab.id));
  return {
    folder_actions:
      context.folder_actions && eligible.length === ids.length && web.length === ids.length,
    selection_has_links: loaded.length !== 0,
    selection_can_split: ids.length === 2 && loaded.length === 2 && !state.split_group,
    selection_close_count: state.nodes.filter(
      (node) =>
        node.section === "today" && node.kind.type === "tab" && webIds.has(node.kind.tab_id),
    ).length,
  };
}

export function validFolderSelection(ids: readonly string[], tabs: readonly { id: string }[]) {
  if (!ids.length || new Set(ids).size !== ids.length) return false;
  const live = new Set(tabs.map((tab) => tab.id));
  return ids.every((id) => live.has(id));
}

export function selectedTabUrls(tabs: readonly TabView[], ids: readonly string[]): string[] {
  const urls = new Map(
    tabs.filter((tab) => (tab.content ?? "web") === "web").map((tab) => [tab.id, tab.url]),
  );
  return [...new Set(ids.map((id) => urls.get(id)).filter((url): url is string => !!url))];
}

/**
 * Framework-free projection admission for privileged browser chrome.
 *
 * Rust emits fixed-width lowercase hexadecimal revisions from one monotonic
 * process-local sequence. Lexicographic ordering is therefore exact. Keep
 * this admission layer independent of Svelte so rendering migrations cannot
 * weaken stale-projection rejection.
 */
export class TabProjectionModel {
  #state: ItemsState;
  #appliedGlobalRevision: string;
  readonly #appliedTabRevisions = new Map<string, string>();

  constructor(initial: ItemsState = initialItemsState()) {
    this.#state = initial;
    this.#appliedGlobalRevision = initial.projection_revision;
    for (const tab of initial.tabs) {
      this.#appliedTabRevisions.set(tab.id, tab.projection_revision);
    }
  }

  get value(): ItemsState {
    return this.#state;
  }

  applySnapshot(candidate: ItemsState): boolean {
    if (candidate.projection_revision <= this.#appliedGlobalRevision) return false;

    this.#appliedGlobalRevision = candidate.projection_revision;
    for (const tab of candidate.tabs) {
      const previous = this.#appliedTabRevisions.get(tab.id);
      if (previous === undefined || tab.projection_revision > previous) {
        this.#appliedTabRevisions.set(tab.id, tab.projection_revision);
      }
    }
    // Native keeps an unchanged tab's revision; keeping its object too means
    // a tab switch re-renders only the rows that changed.
    const kept = new Map(this.#state.tabs.map((tab) => [tab.id, tab]));
    const tabs = candidate.tabs.map((tab) => {
      const previous = kept.get(tab.id);
      return previous?.projection_revision === tab.projection_revision ? previous : tab;
    });
    this.#state = { ...candidate, tabs };
    return true;
  }

  applyTab(tab: TabView): boolean {
    if (!this.#admitTabRevision(tab)) return false;

    const index = this.#state.tabs.findIndex((candidate) => candidate.id === tab.id);
    if (index !== -1) {
      const tabs = this.#state.tabs.slice();
      tabs[index] = tab;
      this.#state = { ...this.#state, tabs };
    }
    return true;
  }

  applyPresentation({ tab, active }: PresentationTab): boolean {
    // A presentation carries the active tab as it was when it was sent. One
    // that arrives after a newer snapshot (a page restored on the way out of
    // Settings, then a new tab opened) still brings its tab up to date, but
    // the snapshot's choice of tab stands.
    const current = tab.projection_revision > this.#appliedGlobalRevision;
    if (!this.#admitTabRevision(tab)) return false;

    const index = this.#state.tabs.findIndex((candidate) => candidate.id === tab.id);
    const tabs = this.#state.tabs.slice();
    if (index !== -1) tabs[index] = tab;
    this.#state = { ...this.#state, tabs, active: current ? active : this.#state.active };
    return true;
  }

  #admitTabRevision(tab: TabView): boolean {
    const previous = this.#appliedTabRevisions.get(tab.id) ?? ZERO_PROJECTION_REVISION;
    if (tab.projection_revision <= previous) return false;

    this.#appliedTabRevisions.set(tab.id, tab.projection_revision);
    if (tab.projection_revision > this.#appliedGlobalRevision) {
      this.#appliedGlobalRevision = tab.projection_revision;
    }
    return true;
  }
}
