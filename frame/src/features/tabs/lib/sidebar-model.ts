import type {
  SidebarNodeView,
  SidebarSectionView,
  SplitGroupView,
  TabView,
} from "$shared/ipc/bindings";

export type SidebarFolderEntry = {
  kind: "folder";
  key: string;
  node: SidebarNodeView & { kind: Extract<SidebarNodeView["kind"], { type: "folder" }> };
  depth: number;
};

export type SidebarTabEntry = {
  kind: "tab";
  key: string;
  node: SidebarNodeView & { kind: { type: "tab"; tab_id: string } };
  tab: TabView;
  depth: number;
  folderColor?: string;
};

export type SidebarEntry = SidebarFolderEntry | SidebarTabEntry;

export type SplitMark = "detached" | "start" | "middle" | "end";

/** Fragments of one background across consecutive visible siblings. Nested
 * headers interrupt a run, so a child's colour never paints another branch. */
export function folderCovers(entries: readonly SidebarEntry[]) {
  const covers = new Map<string, SplitMark>();
  const owner = (entry?: SidebarEntry) =>
    entry?.kind === "folder" ? entry.node.id : entry?.node.parent_id;
  entries.forEach((entry, index) => {
    const id = owner(entry);
    if (!id) return;
    const before = owner(entries[index - 1]) === id;
    const after = owner(entries[index + 1]) === id;
    covers.set(entry.key, before ? (after ? "middle" : "end") : after ? "start" : "detached");
  });
  return covers;
}

export type SidebarTree = Record<SidebarSectionView, SidebarEntry[]>;

const EMPTY_TREE = (): SidebarTree => ({
  favorites: [],
  pinned: [],
  today: [],
});

/**
 * Admits Rust's bounded pre-order sidebar records into a renderable tree.
 *
 * Broken parent links and duplicate references are ignored. Any authoritative
 * TabView left without a valid node is appended to Today so the native
 * presentation barrier can still find exactly one row and fail independently
 * on its exact revision checks.
 */
// The last tree's tab entries, so a row whose tab, node and depth are all as
// they were keeps its entry object and the list leaves it alone.
let previousTabEntries = new Map<string, SidebarTabEntry>();

function tabEntry(
  node: SidebarTabEntry["node"],
  tab: TabView,
  depth: number,
  next: Map<string, SidebarTabEntry>,
  folderColor?: string,
): SidebarTabEntry {
  const key = `tab:${tab.id}`;
  const previous = previousTabEntries.get(key);
  const entry =
    previous !== undefined &&
    previous.tab === tab &&
    previous.depth === depth &&
    previous.node.id === node.id &&
    previous.node.parent_id === node.parent_id &&
    previous.node.section === node.section &&
    previous.folderColor === folderColor
      ? previous
      : { kind: "tab" as const, key, node, tab, depth, folderColor };
  next.set(key, entry);
  return entry;
}

export function sidebarTree(
  nodes: readonly SidebarNodeView[],
  tabs: readonly TabView[],
): SidebarTree {
  const tree = EMPTY_TREE();
  const entries = new Map<string, SidebarTabEntry>();
  const tabsById = new Map(tabs.map((tab) => [tab.id, tab] as const));
  const admittedTabs = new Set<string>();
  const admittedNodes = new Map<
    string,
    { depth: number; section: SidebarSectionView; folder: boolean; color?: string }
  >();

  for (const node of nodes) {
    if (admittedNodes.has(node.id)) continue;

    let depth = 0;
    let color: string | undefined;
    if (node.parent_id !== null) {
      const parent = admittedNodes.get(node.parent_id);
      if (parent === undefined || !parent.folder || parent.section !== node.section) continue;
      depth = parent.depth + 1;
      color = parent.color;
      if (depth > 64) continue;
    }

    if (node.kind.type === "folder") {
      const entry: SidebarFolderEntry = {
        kind: "folder",
        key: `folder:${node.id}`,
        node: node as SidebarFolderEntry["node"],
        depth,
      };
      admittedNodes.set(node.id, {
        depth,
        section: node.section,
        folder: true,
        color: node.kind.appearance?.color ?? color,
      });
      tree[node.section].push(entry);
      continue;
    }

    const tab = tabsById.get(node.kind.tab_id);
    if (tab === undefined || admittedTabs.has(tab.id)) continue;
    const entry = tabEntry(node as SidebarTabEntry["node"], tab, depth, entries, color);
    admittedNodes.set(node.id, { depth, section: node.section, folder: false });
    admittedTabs.add(tab.id);
    tree[node.section].push(entry);
  }

  for (const tab of tabs) {
    if (admittedTabs.has(tab.id)) continue;
    const node: SidebarTabEntry["node"] = {
      id: tab.id,
      parent_id: null,
      section: "today",
      kind: { type: "tab", tab_id: tab.id },
    };
    tree.today.push(tabEntry(node, tab, 0, entries));
  }

  previousTabEntries = entries;
  return tree;
}

/** Validate the native group once against the complete tab projection. */
export function splitMembers(
  split: SplitGroupView | null,
  tabs: readonly TabView[],
): readonly string[] {
  const members = split?.members;
  if (!members || members.length < 2) return [];
  const ids = new Set(tabs.map((tab) => tab.id));
  return new Set(members).size === members.length && members.every((id) => ids.has(id))
    ? members
    : [];
}

/**
 * Join the members when all of them stand in a row under one parent. Members
 * apart from one another each carry the group's mark on their own row; the
 * order and the keyed rows never change.
 */
export function sidebarSplitMarks(
  entries: readonly SidebarEntry[],
  members: readonly string[],
): ReadonlyMap<string, SplitMark> {
  const marks = new Map<string, SplitMark>();
  if (!members.length) return marks;

  const ids = new Set(members);
  const held = entries.flatMap((entry, index) =>
    entry.kind === "tab" && ids.has(entry.tab.id) ? [{ entry, index }] : [],
  );
  const first = held[0];
  const joined =
    held.length === members.length &&
    held.every(
      ({ entry, index }, at) =>
        index === first!.index + at &&
        entry.node.section === first!.entry.node.section &&
        entry.node.parent_id === first!.entry.node.parent_id,
    );
  held.forEach(({ entry }, at) => {
    marks.set(
      entry.tab.id,
      !joined ? "detached" : at === 0 ? "start" : at === held.length - 1 ? "end" : "middle",
    );
  });
  return marks;
}

/** Keep only the active tab, split members and their paths inside folded branches. */
export function visibleFolderEntries(
  entries: readonly SidebarEntry[],
  active: string | null,
  split: readonly string[] = [],
): SidebarEntry[] {
  const keepTabs = new Set([active, ...split]);
  const keepFolders = new Set<string>();
  const byId = new Map(entries.map((entry) => [entry.node.id, entry]));
  for (const entry of entries) {
    if (entry.kind !== "tab" || !keepTabs.has(entry.tab.id)) continue;
    let parent = entry.node.parent_id;
    while (parent !== null && !keepFolders.has(parent)) {
      const folder = byId.get(parent);
      if (folder?.kind !== "folder") break;
      keepFolders.add(parent);
      parent = folder.node.parent_id;
    }
  }

  let foldedDepth: number | undefined;
  return entries.filter((entry) => {
    if (foldedDepth !== undefined && entry.depth <= foldedDepth) foldedDepth = undefined;
    const visible =
      foldedDepth === undefined ||
      (entry.kind === "folder" ? keepFolders.has(entry.node.id) : keepTabs.has(entry.tab.id));
    if (entry.kind === "folder" && entry.node.kind.collapsed) foldedDepth ??= entry.depth;
    return visible;
  });
}

/** Count all tab descendants, not nested folder rows or filtered-out chips. */
export function folderTabCounts(entries: readonly SidebarEntry[]): ReadonlyMap<string, number> {
  const counts = new Map<string, number>();
  const ancestors: SidebarFolderEntry[] = [];
  for (const entry of entries) {
    while (ancestors.length && ancestors[ancestors.length - 1]!.depth >= entry.depth) {
      ancestors.pop();
    }
    if (entry.kind === "folder") {
      counts.set(entry.key, 0);
      ancestors.push(entry);
    } else {
      for (const folder of ancestors) counts.set(folder.key, (counts.get(folder.key) ?? 0) + 1);
    }
  }
  return counts;
}
