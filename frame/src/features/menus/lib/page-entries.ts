import type { IconSvgElement } from "@hugeicons/svelte";
import {
  ArrowLeft01Icon,
  ArrowRight01Icon,
  ClipboardIcon,
  ClipboardPasteIcon,
  Copy01Icon,
  CopyLinkIcon,
  Download04Icon,
  Image01Icon,
  ImageDownload02Icon,
  InspectCodeIcon,
  LinkSquare02Icon,
  PictureInPictureIcon,
  PuzzleIcon,
  Redo02Icon,
  ReloadIcon,
  RepeatIcon,
  ScissorIcon,
  SlidersHorizontalIcon,
  TextSelectionIcon,
  Undo02Icon,
} from "@hugeicons/core-free-icons";
import * as m from "$shared/i18n/messages";
import type { PageMenuCommandView, PageMenuItemView } from "$shared/ipc/bindings";
import type { MenuEntry } from "$shared/ui/Menu";

type Group = "link" | "image" | "media" | "edit" | "page" | "extension" | "inspect";
type Row = {
  group: Group;
  label: () => string;
  icon: IconSvgElement;
  /** Keys the page itself answers to, which no setting can move. */
  keys?: string;
  /** The browser's own command, shown with the keys it has now. */
  bound?: string[];
};

const ROWS: Record<PageMenuCommandView, Row> = {
  open_link_in_new_tab: { group: "link", label: m.page_menu_open_link, icon: LinkSquare02Icon },
  save_link: { group: "link", label: m.page_menu_save_link, icon: Download04Icon },
  copy_link_address: { group: "link", label: m.page_menu_copy_link, icon: CopyLinkIcon },
  open_image_in_new_tab: { group: "image", label: m.page_menu_open_image, icon: Image01Icon },
  save_image: { group: "image", label: m.page_menu_save_image, icon: ImageDownload02Icon },
  copy_image: { group: "image", label: m.page_menu_copy_image, icon: Copy01Icon },
  copy_image_address: {
    group: "image",
    label: m.page_menu_copy_image_address,
    icon: CopyLinkIcon,
  },
  save_media: { group: "media", label: m.page_menu_save_media, icon: Download04Icon },
  loop: { group: "media", label: m.page_menu_loop, icon: RepeatIcon },
  show_controls: {
    group: "media",
    label: m.page_menu_show_controls,
    icon: SlidersHorizontalIcon,
  },
  picture_in_picture: { group: "media", label: m.media_pip, icon: PictureInPictureIcon },
  undo: { group: "edit", label: m.native_undo, icon: Undo02Icon, keys: "Ctrl+Z" },
  redo: { group: "edit", label: m.native_redo, icon: Redo02Icon, keys: "Ctrl+Y" },
  cut: { group: "edit", label: m.native_cut, icon: ScissorIcon, keys: "Ctrl+X" },
  copy: { group: "edit", label: m.native_copy, icon: Copy01Icon, keys: "Ctrl+C" },
  paste: { group: "edit", label: m.native_paste, icon: ClipboardPasteIcon, keys: "Ctrl+V" },
  paste_without_formatting: {
    group: "edit",
    label: m.page_menu_paste_plain,
    icon: ClipboardIcon,
    keys: "Ctrl+Shift+V",
  },
  select_all: {
    group: "edit",
    label: m.native_select_all,
    icon: TextSelectionIcon,
    keys: "Ctrl+A",
  },
  back: {
    group: "page",
    label: m.ui_back,
    icon: ArrowLeft01Icon,
    bound: ["nav.back", "nav.back.alt"],
  },
  forward: {
    group: "page",
    label: m.ui_forward,
    icon: ArrowRight01Icon,
    bound: ["nav.forward", "nav.forward.alt"],
  },
  reload: {
    group: "page",
    label: m.ui_reload,
    icon: ReloadIcon,
    bound: ["nav.reload", "nav.reload.alt"],
  },
  extension: { group: "extension", label: m.section_extensions, icon: PuzzleIcon },
  inspect: { group: "inspect", label: m.page_menu_inspect, icon: InspectCodeIcon },
};

type Numbered = PageMenuItemView & { row: number };

/**
 * The list native sent, in the order it sent it. A row's id is its number
 * there, which is all that goes back. What extensions add stands together
 * under one heading row of ours.
 */
export function pageEntries(
  items: readonly PageMenuItemView[],
  shortcut: (...ids: string[]) => string | undefined,
): MenuEntry[] {
  const numbered: Numbered[] = items.map((item, row) => ({ ...item, row }));
  const under = (parent: number | null) => numbered.filter((item) => item.parent === parent);

  const extension = (item: Numbered): MenuEntry => {
    const label = item.label ?? m.section_extensions();
    if (!item.selectable)
      return { kind: "submenu", label, entries: under(item.row).map(extension) };
    return {
      kind: "item",
      id: String(item.row),
      label,
      ...(item.checked === null ? {} : { checked: item.checked }),
    };
  };

  const entries: MenuEntry[] = [];
  let group: Group | null = null;
  for (const item of under(null)) {
    const row = ROWS[item.command];
    const repeated = row.group === "extension" && group === "extension";
    if (repeated) continue;
    if (group !== null && group !== row.group) entries.push({ kind: "separator" });
    group = row.group;
    if (item.command === "extension") {
      entries.push({
        kind: "submenu",
        label: row.label(),
        icon: row.icon,
        entries: under(null)
          .filter((other) => other.command === "extension")
          .map(extension),
      });
      continue;
    }
    entries.push({
      kind: "item",
      id: String(item.row),
      label: row.label(),
      icon: row.icon,
      hint: row.keys ?? shortcut(...(row.bound ?? [])),
      ...(item.checked === null ? {} : { checked: item.checked }),
    });
  }
  if (under(null).length >= 9) {
    const tools = entries.filter((entry) => {
      if (entry.kind !== "item") return false;
      const command = numbered[Number(entry.id)]?.command;
      return (
        command === "inspect" ||
        command === "copy_image_address" ||
        command === "save_link" ||
        command === "show_controls" ||
        command === "loop"
      );
    });
    if (tools.length >= 2) {
      const main = entries.filter((entry) => !tools.includes(entry));
      const compact = main.filter(
        (entry, i) => entry.kind !== "separator" || (i > 0 && main[i - 1]?.kind !== "separator"),
      );
      if (compact.at(-1)?.kind !== "separator") compact.push({ kind: "separator" });
      compact.push({
        kind: "submenu",
        label: m.menu_more_tools(),
        icon: SlidersHorizontalIcon,
        entries: tools,
      });
      return compact;
    }
  }
  return entries;
}
