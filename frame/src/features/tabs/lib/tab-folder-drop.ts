import { tabs } from "$domain/tabs";
import * as tabDrag from "$session/tab-drag.svelte";
import * as m from "$shared/i18n/messages";
import type { RowDrop } from "$session/row-drag.svelte";

const rowSelector = "[data-zephium-tab-id]";
const folderSelector = "[data-tab-folder-id]";
const sectionSelector = "[data-folder-drop-section]";
type FolderSection = "pinned" | "today";

function placement(point: RowDrop, rect: DOMRect, horizontal: boolean) {
  const size = horizontal ? rect.width : rect.height;
  const offset = horizontal ? point.x - rect.left : point.y - rect.top;
  return {
    center: size > 0 && offset >= size * 0.25 && offset <= size * 0.75,
    after: offset > size / 2,
  };
}

/** A centre drop joins or creates a group; an edge stays a reorder. The
 * original slots hold still while the drag preview animates the live rows. */
export function dropOnTabFolder(drop: RowDrop, axis: "x" | "y"): boolean {
  const webTab = (id: string) => {
    const tab = tabs.tabs().find((candidate) => candidate.id === id);
    return tab !== undefined && (tab.content ?? "web") === "web";
  };
  const nodes = tabs.sidebarNodes();
  const tabNode = (id: string) =>
    nodes.find((node) => node.kind.type === "tab" && node.kind.tab_id === id);
  const source = tabNode(drop.id);
  if (!source || source.section === "favorites" || !webTab(drop.id) || tabs.inSplit(drop.id))
    return false;

  const original = drop.originalRow?.element;
  const folder = original
    ? original.querySelector<HTMLElement>(folderSelector)
    : drop.over?.closest<HTMLElement>(folderSelector);
  const row = original
    ? original.matches(rowSelector)
      ? original
      : original.querySelector<HTMLElement>(rowSelector)
    : drop.over?.closest<HTMLElement>(rowSelector);
  const horizontal = axis === "x" || !!(original ?? drop.over)?.closest("[data-tile-row]");
  // Only top-level slots can receive a tab coming out of a folder. The far
  // edge after a folder belongs after its entire subtree, not before a child.
  function moveToRoot(section: FolderSection, near: string | null, after: boolean): boolean {
    if (source?.parent_id == null) return false;
    const roots = nodes.filter((node) => node.section === section && node.parent_id === null);
    const index = near === null ? -1 : roots.findIndex((root) => root.id === near);
    if (index < 0 && near !== null) return false;
    const before = index < 0 ? null : (roots[index + Number(after)]?.id ?? null);
    if (section === "pinned") void tabs.setPinned(drop.id, true, before);
    else void tabDrag.move(drop.id, false, before);
    return true;
  }

  if (folder?.dataset.tabFolderId) {
    const target = nodes.find(
      (node) => node.id === folder.dataset.tabFolderId && node.kind.type === "folder",
    );
    if (!target || target.section === "favorites") return false;
    const rect = drop.originalRow?.rect ?? folder.getBoundingClientRect();
    const point = placement(drop, rect, horizontal);
    if (point.center) {
      if (target.id !== source.parent_id)
        void tabs.changeFolder({ action: "move_in", id: drop.id, folder: target.id });
      return true;
    }
    return moveToRoot(target.section, target.id, point.after);
  }

  const id = row?.dataset.zephiumTabId;
  if (!row || !id) {
    const section = drop.over?.closest<HTMLElement>(sectionSelector)?.dataset.folderDropSection;
    return section === "today" || section === "pinned" ? moveToRoot(section, null, false) : false;
  }
  if (id === drop.id) return false;
  const target = tabNode(id);
  if (!target || target.section === "favorites") return false;
  const rect = drop.originalRow?.rect ?? row.getBoundingClientRect();
  const point = placement(drop, rect, horizontal);

  if (target.parent_id === null && (!point.center || source.parent_id !== null)) {
    return moveToRoot(target.section, target.id, point.after);
  }
  if (!point.center || !webTab(id) || tabs.inSplit(id)) return false;
  if (target.parent_id !== null) {
    if (target.parent_id !== source.parent_id)
      void tabs.changeFolder({ action: "move_in", id: drop.id, folder: target.parent_id });
  } else if (target.section === source.section) {
    void tabs.changeFolder({
      action: "group",
      tabs: [id, drop.id],
      name: m.tab_folder_default_name(),
    });
  } else {
    return false;
  }
  return true;
}
