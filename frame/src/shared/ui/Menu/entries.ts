import type { IconSvgElement } from "@hugeicons/svelte";

export type MenuEntry =
  | {
      kind: "item";
      id: string;
      label: string;
      icon?: IconSvgElement;
      /** A site's own mark, drawn in place of `icon` once it has arrived. */
      site?: { image: ImageData | null; tone?: "dark" | "light" | "mid" };
      /** A mark shipped with the app, drawn in place of `icon`. */
      image?: string;
      hint?: string;
      checked?: boolean;
      danger?: boolean;
      disabled?: boolean;
    }
  | { kind: "separator" }
  | { kind: "heading"; label: string }
  | {
      kind: "swatches";
      label: string;
      choices: { id: string; label: string; image: ImageData | null; checked: boolean }[];
    }
  | {
      kind: "submenu";
      label: string;
      icon?: IconSvgElement;
      entries: MenuEntry[];
    };
