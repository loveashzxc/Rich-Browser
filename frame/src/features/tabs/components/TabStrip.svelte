<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Add01Icon } from "@hugeicons/core-free-icons";
  import {
    folderCovers,
    folderTabCounts,
    sidebarSplitMarks,
    splitMembers,
    visibleFolderEntries,
    type SidebarEntry,
    type SidebarFolderEntry,
  } from "../lib/sidebar-model";
  import type { TabView } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import { favicons } from "$domain/favicons";
  import { preferences } from "$domain/preferences";
  import { uiCommands as ui } from "$domain/ui-commands";
  import * as tabLayout from "$session/tab-layout.svelte";
  import * as tabDrag from "$session/tab-drag.svelte";
  import { RowDrag } from "$session/row-drag.svelte";
  import { ListMotion } from "$shared/lib/list-motion";
  import Icon from "$shared/ui/Icon";
  import DragMark from "$shared/ui/DragMark";
  import { untrack, type Snippet } from "svelte";
  import type { TabTileProps } from "../lib/tab-tile";
  import TabChip from "./TabChip.svelte";
  import FolderRow from "./FolderRow.svelte";
  import RailSpaces from "./RailSpaces.svelte";
  import * as requests from "../lib/space-requests.svelte";
  import { openOnBackgroundMiddleClick } from "../lib/middle-click";
  import { dropOnTabFolder, tabFolderDropTarget } from "../lib/tab-folder-drop";
  import { TabSelection } from "../lib/tab-selection.svelte";
  import {
    clearsSelectionOnClick,
    isSelectAllTabs,
    onNativePageClick,
    isSelectionModifier,
    isSplitClick,
  } from "../lib/tab-selection";

  let {
    pinned,
    favorites,
    today,
    splitting,
    onSelect,
    leading,
    trailing,
    essentialTile,
  }: {
    pinned: SidebarEntry[];
    favorites: SidebarEntry[];
    today: SidebarEntry[];
    splitting: boolean;
    onSelect: (id: string) => void;
    /** What stands before the spaces: the environment switch. */
    leading?: Snippet;
    /** What stands after the new-tab button: search, the shelf, profiles. */
    trailing?: Snippet;
    /** How a kept site draws its tile; the host chooses, as the dock does. */
    essentialTile?: Snippet<[TabTileProps]>;
  } = $props();

  const tabsOf = (entries: SidebarEntry[]): TabView[] =>
    entries.flatMap((entry) => (entry.kind === "tab" ? [entry.tab] : []));
  let pinnedTabs = $derived(tabsOf(pinned));
  let favoriteTabs = $derived(tabsOf(favorites));
  const members = $derived(splitMembers(tabs.splitGroup(), tabs.tabs()));
  const visiblePinned = $derived(visibleFolderEntries(pinned, tabs.activeId(), members));
  const visibleToday = $derived(visibleFolderEntries(today, tabs.activeId(), members));
  const pinnedCovers = $derived(folderCovers(visiblePinned));
  const todayCovers = $derived(folderCovers(visibleToday));
  const todayMarks = $derived(sidebarSplitMarks(visibleToday, members));
  const pinnedFolderCounts = $derived(folderTabCounts(pinned));
  const todayFolderCounts = $derived(folderTabCounts(today));
  const visibleTodayFolders = $derived(
    visibleToday.filter((entry) => entry.kind === "folder").length,
  );

  const compactTodayFolders = $derived(
    visibleToday.filter(
      (entry) =>
        entry.kind === "folder" &&
        entry.node.kind.collapsed &&
        !entry.node.kind.appearance?.show_title,
    ),
  );
  const titledFolderWidth = $derived(
    visibleToday.reduce(
      (width, entry) =>
        entry.kind === "folder" && !compactTodayFolders.includes(entry)
          ? width + folderRoom(entry.key)
          : width,
      0,
    ),
  );
  // Reserve only the badge's measured single-digit width and additional
  // count digits, not the former title slot. Ordinary tab bases stay fixed.
  const compactFolderWidth = $derived(
    compactTodayFolders.reduce(
      (width, folder) =>
        width + 34 + 7 * (String(todayFolderCounts.get(folder.key) ?? 0).length - 1),
      0,
    ),
  );
  let rail = $state<HTMLElement>();

  // A folder asks for as much of the strip as its name needs, within reason,
  // and gives it up with the tabs. The strip's basis has to be a definite
  // size, so the names are measured rather than left to the layout.
  let folderRooms = $state.raw<ReadonlyMap<string, number>>(new Map());
  const folderRoom = (key: string) => folderRooms.get(key) ?? 132;
  $effect(() => {
    void visiblePinned;
    void visibleToday;
    const rooms: [string, number][] = [];
    for (const row of rail?.querySelectorAll<HTMLElement>(".strip-folder") ?? []) {
      const key = row.dataset.motionKey;
      const title = row.querySelector<HTMLElement>(".group-title");
      const button = title?.parentElement;
      if (!key || !title || !button) continue;
      const text = document.createRange();
      text.selectNodeContents(title);
      const around = button.getBoundingClientRect().width - title.getBoundingClientRect().width;
      const needed = Math.ceil(text.getBoundingClientRect().width + around) + 1;
      rooms.push([key, Math.max(90, Math.min(260, needed))]);
    }
    folderRooms = new Map(rooms);
  });
  const selection = new TabSelection();
  $effect(() => onNativePageClick(() => selection.clear()));
  const selectionOrder = $derived(tabsOf([...visiblePinned, ...visibleToday]).map((tab) => tab.id));
  const selectedIds = $derived(
    splitting ? [] : selectionOrder.filter((id) => selection.value.ids.includes(id)),
  );

  $effect(() => {
    const scope = JSON.stringify([tabs.profile()?.id, tabs.activeSpaceId()]);
    const ids = selectionOrder;
    const split = splitting;
    untrack(() => {
      selection.reconcile(scope, ids);
      if (split) selection.clear();
    });
  });

  function clearOnClick(event: MouseEvent) {
    if (selection.value.ids.length > 0 && clearsSelectionOnClick(event)) selection.clear();
  }

  function keydown(event: KeyboardEvent) {
    if (!splitting && isSelectAllTabs(event) && rail?.contains(document.activeElement)) {
      event.preventDefault();
      selection.all(selectionOrder, tabs.activeId());
      return;
    }
    escapeSelection(event);
  }

  function escapeSelection(event: KeyboardEvent) {
    if (
      event.defaultPrevented ||
      event.key !== "Escape" ||
      event.isComposing ||
      event.keyCode === 229 ||
      !rail?.contains(document.activeElement) ||
      selectedIds.length === 0
    )
      return;
    selection.clear();
    event.preventDefault();
    event.stopPropagation();
  }

  function toggleFolder(folder: SidebarFolderEntry) {
    void tabs.changeFolder({
      action: "set_collapsed",
      folder: folder.node.id,
      collapsed: !folder.node.kind.collapsed,
    });
  }

  // The rail's spaces, in the strip's head: a short stack under the mark.
  const space = $derived(tabs.profile()?.kind === "incognito" ? undefined : tabs.activeSpace());
  const backgroundClick = openOnBackgroundMiddleClick(tabs.open);

  // Making or editing a space from a menu opens the column in place for it,
  // exactly as the rail's head does; the card carries the editor here.
  $effect(() => {
    const command = ui.uiCommand();
    if (command.id !== "space.new" && command.id !== "space.edit") return;
    untrack(() => {
      if (!requests.claim(command.seq) || space === undefined) return;
      requests.openInColumn(command.id === "space.new" ? "new" : "edit");
    });
  });

  function sectionOf(id: string): "pinned" | "favorites" | "today" {
    if (pinnedTabs.some((tab) => tab.id === id)) return "pinned";
    if (favoriteTabs.some((tab) => tab.id === id)) return "favorites";
    return "today";
  }

  async function pinFromSplit(id: string, before: string | null) {
    await tabDrag.leaveSplit(id, { essential: false, before: null });
    if (!tabDrag.moveFailed()) await tabs.setPinned(id, true, before);
  }

  /** Where a drag across the strip lands: among the open tabs it reorders,
   *  onto the pinned or kept clusters it joins them, anywhere else on the
   *  page below it hands the tab to native split. */
  function dropOnStrip(
    id: string,
    x: number,
    y: number,
    over: Element | null,
    before: string | null,
    page: boolean,
  ) {
    const essentialDrop = over?.closest("[data-essentials-drop]");
    const pinnedDrop = over?.closest("[data-pinned-drop]");
    const todayDrop = over?.closest("[data-tabs-drop]");
    if (essentialDrop && !tabDrag.keepable(id)) return;
    if (tabs.inSplit(id) && (essentialDrop || todayDrop || pinnedDrop)) {
      if (pinnedDrop && !essentialDrop) void pinFromSplit(id, before);
      else void tabDrag.leaveSplit(id, { essential: !!essentialDrop, before });
      return;
    }
    if (essentialDrop) {
      void tabDrag.move(id, true, before);
      return;
    }
    if (pinnedDrop) {
      if (!tabs.inSplit(id) && sectionOf(id) !== "favorites") void tabs.setPinned(id, true, before);
      return;
    }
    if (todayDrop) {
      const from = sectionOf(id);
      if (from === "pinned") void tabs.setPinned(id, false, before);
      else if (from === "favorites") void tabDrag.move(id, false, before);
      return;
    }
    if (page) tabs.dropTab(id, x, y);
  }

  let todayList = $state<HTMLUListElement>();
  let todayScroller = $state<HTMLElement>();
  const todayDrag = new RowDrag({
    list: () => todayList,
    region: () => todayScroller,
    axis: () => "x",
    reorder: (id) => (tabs.inSplit(id) ? null : { essential: false }),
    specialDrop: (drop) => dropOnTabFolder(drop, "x"),
    dropTarget: (point) => tabFolderDropTarget(point, "x"),
    drop: ({ id, x, y, over, before, page }) => dropOnStrip(id, x, y, over, before, page),
  });
  // The pinned and kept clusters hold no order of their own to reorder in
  // place yet; a drag from one is a move, decided where it lands.
  const tileDrag = new RowDrag({
    list: () => todayList,
    axis: () => "x",
    reorder: () => null,
    specialDrop: (drop) => dropOnTabFolder(drop, "x"),
    dropTarget: (point) => tabFolderDropTarget(point, "x"),
    drop: ({ id, x, y, over, before, page }) => dropOnStrip(id, x, y, over, before, page),
  });

  const down =
    (drag: RowDrag) =>
    (event: PointerEvent, tab: TabView): void => {
      drag.down(event, tab.id);
    };
  const move = (drag: RowDrag) => (event: PointerEvent) => drag.move(event);
  const up = (drag: RowDrag) => (event: PointerEvent) => drag.up(event);
  const cancel = (drag: RowDrag) => (event: PointerEvent) => drag.cancel(event);

  function handleContextMenu(event: MouseEvent, tab: TabView) {
    // A DOM menu cannot reach past the chrome WebView, so the tab menu is a
    // real native popup owned by Rust, as in the sidebar.
    event.preventDefault();
    todayDrag.abandon();
    tileDrag.abandon();
    if (selectedIds.length >= 2 && selectedIds.includes(tab.id)) {
      tabs.openSelectionMenu(tab.id, event.clientX, event.clientY, selectedIds);
    } else {
      tabs.openTabMenu(tab.id, event.clientX, event.clientY);
    }
  }

  const selectTab = (drag: RowDrag) => (id: string, event?: MouseEvent) => {
    if (event && !splitting && isSplitClick(event)) {
      if (!drag.swallowClick()) {
        event.preventDefault();
        void tabs.splitByClick(id)?.then((result) => {
          if (result.outcome === "applied") selection.clear();
        });
      }
      return;
    }
    if (!splitting && event && isSelectionModifier(event, false) && selectionOrder.includes(id)) {
      drag.swallowClick();
      const active = tabs.activeId();
      if (event.shiftKey) selection.range(id, active, selectionOrder);
      else selection.toggle(id, active !== null && selectionOrder.includes(active) ? active : null);
      return;
    }
    if (drag.swallowClick()) return;
    selection.plain(id);
    onSelect(id);
  };
  const selectToday = selectTab(todayDrag);
  const selectTile = selectTab(tileDrag);

  // Motion follows the open tabs' shape, not their content: a title or a
  // loading state changing moves nothing.
  const motion = new ListMotion({ enter: () => "rise" });
  let shape = $derived(visibleToday.map((entry) => entry.key).join(" "));
  $effect.pre(() => {
    void shape;
    untrack(() => {
      motion.capture(todayList);
      todayDrag.landed();
    });
  });
  $effect(() => {
    void shape;
    untrack(() => motion.play(todayList));
  });
  $effect(() => () => {
    todayDrag.abandon();
    tileDrag.abandon();
  });

  // The current tab is always in view: a switch from elsewhere (another
  // space's list is a different sheet) scrolls its chip in, nearest first,
  // and so does a strip that lost some of its width.
  function showActive() {
    const id = tabs.activeId();
    if (!id) return;
    todayScroller
      ?.querySelector(`[data-zephium-tab-id="${CSS.escape(id)}"]`)
      ?.scrollIntoView({ inline: "nearest", block: "nearest" });
  }
  let shownActive: string | null = null;
  $effect(() => {
    const id = tabs.activeId();
    if (id === shownActive) return;
    shownActive = id;
    showActive();
  });
  $effect(() => {
    const scroller = todayScroller;
    if (!scroller) return;
    const observer = new ResizeObserver(() => untrack(showActive));
    observer.observe(scroller);
    return () => observer.disconnect();
  });

  // The spaces stack hangs below the strip; native cuts the chrome over the
  // page beneath it while it is out, and lowers it on close. The stack names
  // its own element, so the strip never guesses it by selector.
  const spacesPanel = {};
</script>

<svelte:window onkeydown={keydown} onclickcapture={clearOnClick} />

<!--
  The open tabs across the top, as the rail reads them down the column:
  spaces first, then the pinned marks and the kept sites standing apart,
  then the open tabs sharing the rest of the row, and the way to open one
  more after them. Folders flatten here, as they do in the rail.
-->
<nav
  bind:this={rail}
  class="tab-strip"
  data-caption-row
  aria-label={m.open_tabs()}
  data-close-buttons={preferences.value("tabs.close-button")}
  {...backgroundClick}
>
  <div class="strip-leading">
    {@render leading?.()}
    {#if space}<RailSpaces
        active={space}
        onPanelOpen={(panel) => tabLayout.showPanel(spacesPanel, panel)}
        onPanelClose={() => tabLayout.hidePanel(spacesPanel)}
      />{/if}
  </div>
  {#if visiblePinned.length > 0}
    <ul
      class="strip-pinned"
      data-pinned-drop
      data-folder-drop-section="pinned"
      aria-label={m.pinned_tabs()}
    >
      {#each visiblePinned as entry, index (entry.key)}
        {#if entry.kind === "folder"}
          <FolderRow
            motionKey={entry.key}
            name={entry.node.kind.name}
            appearance={entry.node.kind.appearance}
            id={entry.node.id}
            cover={pinnedCovers.get(entry.key)}
            count={pinnedFolderCounts.get(entry.key)}
            depth={entry.depth}
            expanded={!entry.node.kind.collapsed}
            ontoggle={() => toggleFolder(entry)}
            compact
            room={folderRoom(entry.key)}
            class="strip-folder"
          />
        {:else}
          {@const tab = entry.tab}
          <TabChip
            cascade={index + 1}
            {tab}
            folderColor={entry.folderColor}
            cover={pinnedCovers.get(entry.key)}
            splitMark={members.includes(tab.id) ? "detached" : undefined}
            active={tab.id === tabs.activeId()}
            selected={selectedIds.includes(tab.id)}
            multiSelecting={selectedIds.length >= 2}
            pinned
            closable={false}
            splitCandidate={splitting && tab.id !== tabs.activeId()}
            onSelect={selectTile}
            onClose={tabs.close}
            onContextMenu={handleContextMenu}
            onPointerDown={down(tileDrag)}
            onPointerMove={move(tileDrag)}
            onPointerUp={up(tileDrag)}
            onPointerCancel={cancel(tileDrag)}
          />
        {/if}
      {/each}
    </ul>
  {/if}
  {#if favoriteTabs.length > 0}
    <ul
      class="strip-favorites"
      data-essentials-drop
      data-over={tabDrag.overEssentials()}
      aria-label={m.essentials()}
    >
      {#each favoriteTabs as tab (tab.id)}
        {#if essentialTile}{@render essentialTile({
            tab,
            active: tab.id === tabs.activeId(),
            splitCandidate: splitting && tab.id !== tabs.activeId(),
            onSelect: selectTile,
            onContextMenu: handleContextMenu,
            onPointerDown: down(tileDrag),
            onPointerMove: move(tileDrag),
            onPointerUp: up(tileDrag),
            onPointerCancel: cancel(tileDrag),
          })}{:else}<TabChip
            {tab}
            splitMark={members.includes(tab.id) ? "detached" : undefined}
            active={tab.id === tabs.activeId()}
            pinned
            closable={false}
            splitCandidate={splitting && tab.id !== tabs.activeId()}
            onSelect={selectTile}
            onClose={tabs.close}
            onContextMenu={handleContextMenu}
            onPointerDown={down(tileDrag)}
            onPointerMove={move(tileDrag)}
            onPointerUp={up(tileDrag)}
            onPointerCancel={cancel(tileDrag)}
          />{/if}
      {/each}
    </ul>
    <span class="strip-divider" aria-hidden="true"></span>
  {/if}
  <div
    bind:this={todayScroller}
    class="strip-scroller"
    style:--tab-count={tabsOf(visibleToday).length}
    style:--folder-count={visibleTodayFolders - compactTodayFolders.length}
    style:--folder-width={titledFolderWidth + "px"}
    style:--compact-folder-count={compactTodayFolders.length}
    style:--compact-folder-width={compactFolderWidth + "px"}
    data-tauri-drag-region
    data-tabs-drop
    data-folder-drop-section="today"
    data-tab-list-background
  >
    <ul bind:this={todayList} class="strip-tabs" data-tauri-drag-region role="list">
      {#each visibleToday as entry, index (entry.key)}
        {#if entry.kind === "folder"}
          <FolderRow
            motionKey={entry.key}
            name={entry.node.kind.name}
            appearance={entry.node.kind.appearance}
            id={entry.node.id}
            cover={todayCovers.get(entry.key)}
            count={todayFolderCounts.get(entry.key)}
            carriable
            depth={entry.depth}
            expanded={!entry.node.kind.collapsed}
            ontoggle={() => toggleFolder(entry)}
            compact
            room={folderRoom(entry.key)}
            class="strip-folder"
          />
        {:else}
          {@const tab = entry.tab}
          <TabChip
            cascade={index + 1}
            {tab}
            folderColor={entry.folderColor}
            cover={todayCovers.get(entry.key)}
            splitMark={todayMarks.get(tab.id)}
            active={tab.id === tabs.activeId()}
            selected={selectedIds.includes(tab.id)}
            multiSelecting={selectedIds.length >= 2}
            closable={!tabs.loneNewTab(tab.id)}
            splitCandidate={splitting && tab.id !== tabs.activeId()}
            onSelect={selectToday}
            onClose={tabs.close}
            onContextMenu={handleContextMenu}
            onPointerDown={down(todayDrag)}
            onPointerMove={move(todayDrag)}
            onPointerUp={up(todayDrag)}
            onPointerCancel={cancel(todayDrag)}
          />
        {/if}
      {/each}
    </ul>
  </div>
  <button
    type="button"
    class="strip-new"
    title={m.new_tab()}
    aria-label={m.new_tab()}
    onclick={tabs.open}
  >
    <Icon icon={Add01Icon} size={16} />
  </button>
  <div
    class="strip-space"
    data-tabs-drop
    data-folder-drop-section="today"
    data-tab-list-background
    data-tauri-drag-region
    aria-hidden="true"
  ></div>
  <div class="strip-trailing">{@render trailing?.()}</div>
  <span class="strip-caption" aria-hidden="true"></span>
</nav>

{#if todayDrag.ghost !== null}{@const held = tabs
    .tabs()
    .find((tab) => tab.id === todayDrag.ghost?.id)}<DragMark
    x={todayDrag.ghost.x}
    y={todayDrag.ghost.y}
    image={favicons.image(held?.icon)}
    tone={favicons.tone(held?.icon)}
    title={held?.title}
  />{/if}
{#if tileDrag.ghost !== null}{@const held = tabs
    .tabs()
    .find((tab) => tab.id === tileDrag.ghost?.id)}<DragMark
    x={tileDrag.ghost.x}
    y={tileDrag.ghost.y}
    image={favicons.image(held?.icon)}
    tone={favicons.tone(held?.icon)}
    title={held?.title}
  />{/if}

<style>
  .tab-strip {
    position: relative;
    display: flex;
    align-items: center;
    height: calc(var(--u) + 4px);
    min-width: 0;
    gap: 3px;
    padding: 2px;
  }

  .strip-leading {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
  }

  .strip-leading :global(.rail-spaces) {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  .strip-leading :global(.rail-spaces:focus-visible) {
    width: var(--u);
    height: var(--u);
    clip-path: none;
    z-index: 2;
    background: var(--color-chrome);
  }

  .strip-leading :global(.rail-item) {
    border-radius: var(--radius-row);
  }

  .strip-pinned {
    display: flex;
    flex: none;
    max-width: 35%;
    overflow-x: auto;
    scrollbar-width: none;
    align-items: center;
    gap: 3px;
  }

  .strip-favorites {
    display: flex;
    flex: none;
    align-items: center;
    gap: 3px;
    border-radius: var(--radius-row);
  }

  .strip-favorites[data-over="true"] {
    box-shadow: inset 0 0 0 1px var(--color-accent);
  }

  .strip-favorites :global(.essential) {
    width: var(--u);
  }

  .strip-favorites :global(.essential > button[data-plate]) {
    height: var(--u);
  }

  .strip-divider {
    flex: none;
    align-self: center;
    width: 1px;
    height: 20px;
    margin-inline: 4px;
    background: var(--color-border);
  }

  /* The open tabs share the strip's own width: the scroller's basis is the
     width its tabs would have at 173px, a definite size from their number,
     so the new-tab button stands right after the last tab. As the window
     narrows the current tab and the folders keep their names and the others
     give up evenly, until only their marks remain and the row itself scrolls,
     the button staying in view to its right. Sizing the scroller from its contents instead would measure
     titles, not the basis, and crush every tab toward its minimum. */
  .strip-scroller {
    --current-tab: clamp(126px, 14vw, 190px);

    flex: 0 1
      max(
        0px,
        calc(
          var(--tab-count, 0) * 173px + var(--current-extra, 0px) + var(--folder-width, 0px) +
            var(--compact-folder-width, 0px) +
            (var(--tab-count, 0) + var(--folder-count, 0) + var(--compact-folder-count, 0) - 1) *
            3px
        )
      );
    min-width: 0;
    overflow: auto hidden;
    scrollbar-width: none;
    overscroll-behavior: contain;
  }

  .strip-scroller:has(:global(.top-tab[data-selected="true"]:not([data-split-mark]))) {
    --current-extra: max(0px, var(--current-tab) - 173px);
  }

  .strip-scroller::-webkit-scrollbar {
    display: none;
  }

  .strip-tabs {
    display: flex;
    align-items: center;
    gap: 3px;
    height: 100%;
    min-height: var(--u);
  }

  .strip-tabs > :global(li) {
    flex: 0 1 173px;
    min-width: 30px;
  }

  /* Beside a sound or a close control that always shows, the mark needs a
     second place; a recording is a badge of its own between them. */
  .strip-tabs > :global(.top-tab[data-marks]) {
    min-width: 53px;
  }

  .strip-tabs > :global(.top-tab[data-marks="capture"]) {
    min-width: 72px;
  }

  .strip-tabs > :global(.top-tab[data-selected="true"]) {
    min-inline-size: var(--current-tab);
  }

  .strip-tabs > :global(.strip-folder),
  .strip-pinned > :global(.strip-folder) {
    flex: 0 1 var(--folder-room);
    min-width: min(var(--folder-room), 160px);
    max-width: var(--folder-room);
  }

  .strip-tabs > :global(.strip-folder[data-compact-folder]),
  .strip-pinned > :global(.strip-folder[data-compact-folder]) {
    flex: 0 0 max-content;
    min-inline-size: 0;
  }

  .strip-tabs > :global(.top-tab[data-split-mark]:not([data-selected="true"])) {
    min-inline-size: 88px;
  }

  /* The pair takes two tabs' room between them, the mark on their seam
     included, and gives it up evenly. */
  .strip-tabs > :global(.top-tab[data-split-mark="start"]:has(> .split-seam)) {
    flex: 0 0.92 188px;
    min-inline-size: 154px;
  }

  .strip-tabs > :global(.top-tab[data-split-mark="start"]:has(> .split-seam) + .top-tab) {
    flex: 0 1.095 158px;
    min-inline-size: 126px;
  }

  .strip-new {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--u);
    height: var(--u);
    padding: 0;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .strip-new:hover {
    background: var(--row-hover);
    color: var(--color-label-secondary);
  }

  /* What the tabs leave over: still the window's drag handle and a drop
     target for tabs, never less than 64px. */
  .strip-space {
    flex: 1 0 64px;
    align-self: stretch;
    min-width: 0;
  }

  .strip-trailing {
    display: flex;
    flex: none;
    align-items: center;
    gap: 4px;
  }

  /* The native caption buttons stand over the strip's trailing corner on
     Windows; the row keeps their room so no tab slides beneath them. The
     strip's own 3px gap and 2px padding are part of it. */
  .strip-caption {
    flex: none;
    width: calc(var(--caption-room) - 5px);
  }
</style>
