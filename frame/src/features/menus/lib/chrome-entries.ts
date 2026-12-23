import type { IconSvgElement } from "@hugeicons/svelte";
import {
  Add01Icon,
  ArrowLeft01Icon,
  ArrowRight01Icon,
  ArrowDataTransferHorizontalIcon,
  ArrowTurnBackwardIcon,
  Bookmark02Icon,
  BookmarkAdd01Icon,
  BrowserIcon,
  Cancel01Icon,
  CancelCircleIcon,
  Moon02Icon,
  CheckListIcon,
  Clock01Icon,
  Copy01Icon,
  CopyLinkIcon,
  Delete02Icon,
  Download04Icon,
  EraserIcon,
  Folder01Icon,
  FolderAddIcon,
  FolderRemoveIcon,
  Globe02Icon,
  HistoryIcon,
  IncognitoIcon,
  Layers01Icon,
  LayoutTwoColumnIcon,
  LinkSquare02Icon,
  MinusSignIcon,
  Note01Icon,
  PencilEdit02Icon,
  PinIcon,
  PinOffIcon,
  PuzzleIcon,
  ReloadIcon,
  Settings02Icon,
  Shield01Icon,
  SidebarLeftIcon,
  SlidersHorizontalIcon,
  SquareIcon,
  StarIcon,
  StopCircleIcon,
  TextFontIcon,
  ViewOffSlashIcon,
  VolumeHighIcon,
  VolumeOffIcon,
  ArrowUpRight01Icon,
} from "@hugeicons/core-free-icons";
import type { ChromeMenuGlyphView, ChromeMenuItemView } from "$shared/ipc/bindings";
import { acceleratorKeys } from "$shared/lib/accelerator";
import { rgbaImage } from "$shared/lib/rgba-image";
import type { MenuEntry } from "$shared/ui/Menu";

type Item = Extract<MenuEntry, { kind: "item" }>;

const stroke = {
  stroke: "currentColor",
  strokeLinecap: "round",
  strokeLinejoin: "round",
  strokeWidth: "1.5",
};
/** Two halves drawn apart. The set has no such icon. */
const UnsplitIcon: IconSvgElement = [
  ["path", { d: "M9 5H5a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h4", ...stroke, key: "0" }],
  ["path", { d: "M15 5h4a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-4", ...stroke, key: "1" }],
  ["path", { d: "M12 3v18", ...stroke, key: "2" }],
];

const GLYPHS: Record<ChromeMenuGlyphView, IconSvgElement> = {
  back: ArrowLeft01Icon,
  forward: ArrowRight01Icon,
  reload: ReloadIcon,
  duplicate: Copy01Icon,
  copy_link: CopyLinkIcon,
  bookmark_add: BookmarkAdd01Icon,
  bookmarks: Bookmark02Icon,
  folder: Folder01Icon,
  folder_add: FolderAddIcon,
  folder_remove: FolderRemoveIcon,
  name: TextFontIcon,
  essential: StarIcon,
  pin: PinIcon,
  unpin: PinOffIcon,
  split: LayoutTwoColumnIcon,
  unsplit: UnsplitIcon,
  swap: ArrowDataTransferHorizontalIcon,
  close: Cancel01Icon,
  close_many: CancelCircleIcon,
  sleep: Moon02Icon,
  mute: VolumeOffIcon,
  unmute: VolumeHighIcon,
  stop_capture: StopCircleIcon,
  clear_data: EraserIcon,
  open: ArrowUpRight01Icon,
  open_new_tab: LinkSquare02Icon,
  rename: PencilEdit02Icon,
  delete: Delete02Icon,
  new_tab: Add01Icon,
  reopen: ArrowTurnBackwardIcon,
  private: IncognitoIcon,
  window: BrowserIcon,
  sidebar: SidebarLeftIcon,
  protection: Shield01Icon,
  hide_elements: ViewOffSlashIcon,
  extension: PuzzleIcon,
  options: SlidersHorizontalIcon,
  settings: Settings02Icon,
  notes: Note01Icon,
  tasks: CheckListIcon,
  time: Clock01Icon,
  history: HistoryIcon,
  downloads: Download04Icon,
  space: Layers01Icon,
  site: Globe02Icon,
  minimize: MinusSignIcon,
  maximize: SquareIcon,
};

type Numbered = ChromeMenuItemView & { row: number };

/** The rows of a menu native built, each with its number there for an id. */
export function chromeEntries(
  items: readonly ChromeMenuItemView[],
  siteMark: (address: string) => Item["site"] | null,
): MenuEntry[] {
  const numbered: Numbered[] = items.map((item, row) => ({ ...item, row }));

  const entry = (item: Numbered): MenuEntry => {
    if (item.kind === "separator") return { kind: "separator" };
    if (item.kind === "swatches")
      return {
        kind: "swatches",
        label: item.label,
        choices: numbered
          .filter((choice) => choice.parent === item.row)
          .map((choice) => ({
            id: String(choice.row),
            label: choice.label,
            image: choice.icon === null ? null : rgbaImage(choice.icon),
            checked: choice.checked === true,
          })),
      };
    const icon = item.glyph === null ? undefined : GLYPHS[item.glyph];
    if (item.kind === "submenu")
      return { kind: "submenu", label: item.label, icon, entries: under(item.row) };
    const own = item.icon === null ? null : rgbaImage(item.icon);
    const site = own ? { image: own } : item.site === null ? null : siteMark(item.site);
    return {
      kind: "item",
      id: String(item.row),
      label: item.label,
      icon,
      ...(site ? { site } : {}),
      ...(item.accelerator === null
        ? {}
        : { hint: acceleratorKeys(item.accelerator, false).join("+") }),
      ...(item.checked === null ? {} : { checked: item.checked }),
      danger: item.danger,
      disabled: !item.enabled,
    };
  };
  const under = (parent: number | null) =>
    numbered.filter((item) => item.parent === parent).map(entry);

  return under(null);
}
