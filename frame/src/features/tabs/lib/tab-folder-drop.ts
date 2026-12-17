import { tabs } from "$domain/tabs";
import * as m from "$shared/i18n/messages";
import type { RowDrop } from "$session/row-drag.svelte";

const rowSelector = "[data-zephium-tab-id]";
const folderSelector = "[data-tab-folder-id]";

/** A centre drop groups, a drop on a folder enters it, and an edge keeps
 * normal sorting. Use the original slot so the reorder preview can't change
 * which row the pointer was aimed at. */
export function dropOnTabFolder(drop: RowDrop, axis: "x" | "y"): boolean {
  const webTab = (id: string) => {
    const tab = tabs.tabs().find((candidate) => candidate.id === id);
    return tab !== undefined && (tab.content ?? "web") === "web";
  };
  const nodes = tabs.sidebarNodes();
  const source = nodes.find((node) => node.kind.type === "tab" && node.kind.tab_id === drop.id);
  if (!source || source.section === "favorites" || !webTab(drop.id) || tabs.inSplit(drop.id)) {
    return false;
  }

  const original = drop.originalRow?.element;
  const folder = original
    ? original.querySelector<HTMLElement>(folderSelector)
    : drop.over?.closest<HTMLElement>(folderSelector);
  if (folder?.dataset.tabFolderId) {
    const id = folder.dataset.tabFolderId;
    if (
      nodes.some(
        (node) => node.id === id && node.kind.type === "folder" && node.section === source.section,
      )
    ) {
      void tabs.changeFolder({ action: "move_in", id: drop.id, folder: id });
      return true;
    }
    return false;
  }

  const row = original
    ? original.matches(rowSelector)
      ? original
      : original.querySelector<HTMLElement>(rowSelector)
    : drop.over?.closest<HTMLElement>(rowSelector);
  const id = row?.dataset.zephiumTabId;
  if (!row || !id || id === drop.id || !webTab(id) || tabs.inSplit(id)) return false;
  const rect = drop.originalRow?.rect ?? row.getBoundingClientRect();
  const horizontal = axis === "x" || row.closest("[data-tile-row]") !== null;
  const distance = horizontal ? drop.x - rect.left : drop.y - rect.top;
  const size = horizontal ? rect.width : rect.height;
  if (distance < size * 0.25 || distance > size * 0.75) return false;
  const target = nodes.find((node) => node.kind.type === "tab" && node.kind.tab_id === id);
  if (!target || target.section !== source.section) return false;

  if (target.parent_id !== null) {
    void tabs.changeFolder({ action: "move_in", id: drop.id, folder: target.parent_id });
  } else {
    void tabs.changeFolder({
      action: "group",
      tabs: [id, drop.id],
      name: m.tab_folder_default_name(),
    });
  }
  return true;
}
