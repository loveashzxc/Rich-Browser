import { describe, expect, it } from "vitest";
import type { SidebarNodeView, SplitGroupView, TabView } from "$shared/ipc/bindings";
import {
  folderCovers,
  sidebarSplitMarks,
  sidebarTree,
  splitMembers,
  visibleFolderEntries,
} from "../lib/sidebar-model";

function tab(id: string): TabView {
  return {
    id,
    projection_revision: id.padStart(32, "0"),
    title: `Tab ${id}`,
    url: `https://${id}.example/`,
    loading: false,
    can_go_back: false,
    can_go_forward: false,
    icon: null,
  };
}

function tabNode(
  id: string,
  section: SidebarNodeView["section"] = "today",
  parent_id: string | null = null,
): SidebarNodeView {
  return { id, parent_id, section, kind: { type: "tab", tab_id: id } };
}

function folder(id: string, collapsed: boolean, parent_id: string | null = null): SidebarNodeView {
  return {
    id,
    parent_id,
    section: "today",
    kind: { type: "folder", name: id, collapsed },
  };
}

describe("authoritative sidebar model", () => {
  it("preserves native section, pre-order, and folder depth", () => {
    const nodes: SidebarNodeView[] = [
      {
        id: "f",
        parent_id: null,
        section: "pinned",
        kind: { type: "folder", name: "Work", collapsed: false },
      },
      tabNode("a", "pinned", "f"),
      tabNode("b"),
    ];
    const tree = sidebarTree(nodes, [tab("a"), tab("b")]);

    expect(tree.pinned.map((entry) => [entry.kind, entry.depth])).toEqual([
      ["folder", 0],
      ["tab", 1],
    ]);
    expect(tree.today.map((entry) => entry.key)).toEqual(["tab:b"]);
  });

  it("rejects malformed links while retaining one fallback row per authoritative tab", () => {
    const nodes: SidebarNodeView[] = [
      tabNode("a", "pinned", "missing"),
      tabNode("a"),
      tabNode("a"),
    ];
    const tree = sidebarTree(nodes, [tab("a"), tab("b")]);
    const ids = Object.values(tree)
      .flat()
      .filter((entry) => entry.kind === "tab")
      .map((entry) => (entry.kind === "tab" ? entry.tab.id : ""));

    expect(ids.sort()).toEqual(["a", "b"]);
  });

  it("joins a same-folder split in sidebar order even when pane order differs", () => {
    const all = [tab("a"), tab("b"), tab("c")];
    const tree = sidebarTree(
      [
        folder("work", false),
        tabNode("a", "today", "work"),
        tabNode("b", "today", "work"),
        tabNode("c"),
      ],
      all,
    );
    const split: SplitGroupView = { members: ["b", "a"] };
    const members = splitMembers(split, all);

    expect(members).toEqual(["b", "a"]);
    expect(tree.today.map((entry) => entry.key)).toEqual([
      "folder:work",
      "tab:a",
      "tab:b",
      "tab:c",
    ]);
    expect([...sidebarSplitMarks(tree.today, members)]).toEqual([
      ["a", "start"],
      ["b", "end"],
    ]);
  });

  it("keeps cross-folder, cross-section and nonadjacent members in their own rows", () => {
    const tree = sidebarTree(
      [
        tabNode("pinned", "pinned"),
        folder("first", false),
        tabNode("a", "today", "first"),
        tabNode("outside"),
        folder("second", false),
        tabNode("b", "today", "second"),
        tabNode("c"),
      ],
      ["pinned", "a", "outside", "b", "c"].map(tab),
    );

    expect([...sidebarSplitMarks(tree.today, ["b", "a"])]).toEqual([
      ["a", "detached"],
      ["b", "detached"],
    ]);
    expect([
      ...sidebarSplitMarks([...tree.pinned, ...tree.today], ["pinned", "outside", "c"]),
    ]).toEqual([
      ["pinned", "detached"],
      ["outside", "detached"],
      ["c", "detached"],
    ]);
    // Two neighbours of a larger group apart from the third stand on their own.
    expect([...sidebarSplitMarks(tree.today, ["b", "c", "outside"])]).toEqual([
      ["outside", "detached"],
      ["b", "detached"],
      ["c", "detached"],
    ]);
    expect(tree.today.map((entry) => entry.key)).toEqual([
      "folder:first",
      "tab:a",
      "tab:outside",
      "folder:second",
      "tab:b",
      "tab:c",
    ]);
  });

  it("shows only the active and partner paths inside folded ancestors", () => {
    const all = ["a", "b", "c", "d", "e"].map(tab);
    const nodes = (collapsed: boolean): SidebarNodeView[] => [
      folder("root", collapsed),
      folder("active-path", collapsed, "root"),
      tabNode("a", "today", "active-path"),
      tabNode("b", "today", "active-path"),
      folder("partner-path", collapsed, "root"),
      tabNode("c", "today", "partner-path"),
      folder("other-path", false, "root"),
      tabNode("d", "today", "other-path"),
      tabNode("e"),
    ];
    const folded = sidebarTree(nodes(true), all);
    expect(visibleFolderEntries(folded.today, "a", ["a", "c"]).map((entry) => entry.key)).toEqual([
      "folder:root",
      "folder:active-path",
      "tab:a",
      "folder:partner-path",
      "tab:c",
      "tab:e",
    ]);
    expect([...folderCovers(visibleFolderEntries(folded.today, "a", ["a", "c"]))]).toEqual([
      ["folder:root", "detached"],
      ["folder:active-path", "start"],
      ["tab:a", "end"],
      ["folder:partner-path", "start"],
      ["tab:c", "end"],
    ]);
    const expanded = sidebarTree(nodes(false), all);
    expect(visibleFolderEntries(expanded.today, "a", ["a", "c"])).toEqual(expanded.today);
  });

  it("refuses duplicate, unknown and single-member split projections", () => {
    const all = [tab("a"), tab("b")];
    for (const members of [["a", "a"], ["a", "missing"], ["a"]]) {
      expect(splitMembers({ members }, all)).toEqual([]);
    }
  });
});
