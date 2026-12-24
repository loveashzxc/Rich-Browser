import { CodeIcon, Globe02Icon, PuzzleIcon } from "@hugeicons/core-free-icons";
import type { IconSvgElement } from "@hugeicons/svelte";
import * as m from "$shared/i18n/messages";
import type { TabContentView, TabView } from "$shared/ipc/bindings";

/** The browser's own letter, as the new tab page draws it, fitted to the
 *  24-unit grid every icon shares. */
const BrowserMarkIcon: IconSvgElement = [
  [
    "path",
    {
      d: "M0 0H84C107 0 124 16 124 37C124 56 110 72 88 74L122 108H89L37 55V108H1L15 63Q18 50 32 50H86C103 50 104 24 86 24H22Z",
      fill: "currentColor",
      stroke: "none",
      transform: "translate(0 1.7) scale(0.1935)",
      key: "0",
    },
  ],
];

/** A web tab with nothing open in it yet, however many tabs the window has
 *  and whatever name an older saved session gave it. */
export const isNewTab = (tab: Pick<TabView, "url" | "failure" | "content">) =>
  !tab.url && !tab.failure && (tab.content ?? "web") === "web";

/** What a tab is called on screen. The projected title stays the one native
 *  verifies; a new tab and the browser's own pages are named in the
 *  interface's own language. */
export const tabTitle = (
  tab: Pick<TabView, "title" | "url" | "failure" | "content" | "custom_title">,
) => tab.custom_title || (isNewTab(tab) ? m.new_tab() : (pageTitle(tab.content) ?? tab.title));

function pageTitle(content: TabContentView | undefined) {
  if (content === "settings") return m.menu_settings();
  return content === "extensions" ? m.webext_page_title() : undefined;
}

/** What a tab wears while its site supplies no icon of its own. */
function tabFallbackIcon(content: TabContentView | undefined) {
  if (content === "extensions" || content === "extension_owned") return PuzzleIcon;
  return content === "source" ? CodeIcon : Globe02Icon;
}

/** The fallback for a particular tab: the browser's letter for a new tab. */
export const tabMark = (tab: Pick<TabView, "url" | "failure" | "content">) =>
  isNewTab(tab) ? BrowserMarkIcon : tabFallbackIcon(tab.content);
