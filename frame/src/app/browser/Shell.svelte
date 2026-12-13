<script lang="ts">
  const loadWorkWorkspace = () => import("./WorkWorkspace.svelte");
  // Loaded on the first visit to Work, the only place it shows.
  let accountButton: ReturnType<typeof importAccountButton> | null = null;
  function importAccountButton() {
    return import("$features/account").then((account) => account.loadAccountButton());
  }
  const loadAccountButton = () => (accountButton ??= importAccountButton());
  // Dynamic like the panel's own path to Notes, so the feature's entry is
  // never a startup request.
  const loadNotesPage = () => import("$features/notes").then((notes) => notes.loadNotesPage());
  import LazyView from "$shared/ui/LazyView";
  import { commands, type TabView } from "$shared/ipc/bindings";
  import { newTabImage } from "$session/newtab-background.svelte";
  import SkyLight from "./SkyLight.svelte";
  import RenderBoundary from "$shared/ui/RenderBoundary";
  import { loadClearSiteData, loadSettings } from "$features/settings";
  import { EssentialTile } from "$features/essentials";
  import { AddressField, NavControls, SiteDetails, SiteHead, findInPage } from "$features/address";
  import { SidebarPagePermission } from "$features/permissions";
  import { Dock, ToolShelf } from "$features/dock";
  import { DownloadPulse, DownloadStatus } from "$features/downloads";
  import { loadMediaPlayer } from "$features/media";
  import { mediaPlayer } from "$domain/media-player";
  import { UpdateNotice } from "$features/updates";
  import { EssentialsRail } from "$features/essentials";
  import { chooseFromButtonMenu, ExtensionsSection, PinnedExtensions } from "$features/extensions";
  import { loadWebExtensionManager, StoreInstallRail } from "$features/webext";
  import { sidebarTree, TabStrip } from "$features/tabs";
  import { SidebarBody } from "$features/tabs";
  import { TabList } from "$features/tabs";
  import { TabRail } from "$features/tabs";
  import { loadNavigationError, loadTabCapacityState } from "$features/tabs";
  import { selectionGlide } from "$features/tabs";
  import * as tabDrag from "$session/tab-drag.svelte";
  import * as tabLayout from "$session/tab-layout.svelte";
  import { requestTab } from "$session/work-tab.svelte";
  import { expanded as sidebarWidth, expandBriefly } from "$session/sidebar-mode.svelte";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { untrack, type Component, type Snippet } from "svelte";
  import { clearRequest } from "$domain/site-data";
  import { BlockerShield, HidingBar, hideElements, toggleSiteProtection } from "$features/blocker";

  import { onDestroy, onMount, tick } from "svelte";
  import Button from "$shared/ui/Button";
  import { events } from "$shared/ipc/native-events";
  import { askSettings, handleNativeSection } from "$features/settings";
  import * as m from "$shared/i18n/messages";
  import { surface as browserPage } from "$domain/surface";
  import { loadToolSlot } from "$features/tools";
  import * as toolHost from "$session/tools.svelte";
  import * as notices from "$session/notice.svelte";
  import { SettingsNavigation } from "$features/settings";
  import { loadLibraryPage } from "$features/library";
  import { loadHistoryPage } from "$features/history";
  import { loadSourcePage } from "$features/source";
  import { bookmarkReveal } from "$features/bookmarks";
  import { loadTasksPage } from "$features/tasks";
  import { loadFocusCover, loadTimePage } from "$features/time";
  import { focus } from "$domain/time";
  import { loadNewTabSearch } from "$features/search";
  import { loadNewTab } from "$features/newtab";
  import {
    PrivateBar,
    PrivateReturn,
    Sidebar,
    SidebarNotice,
    UtilityTray,
  } from "$features/sidebar";
  import Icon from "$shared/ui/Icon";
  import {
    SidebarLeftIcon,
    Briefcase02Icon,
    ListViewIcon,
    Bookmark02Icon,
    Download04Icon,
    ArrowLeft01Icon,
    ArrowRight01Icon,
  } from "@hugeicons/core-free-icons";
  import { isHidden, toggleMode } from "$session/sidebar-mode.svelte";
  import { IS_MAC, IS_WINDOWS } from "$shared/platform";
  import { installChromeMenu } from "$shared/lib/chrome-menu";
  import { tabs } from "$domain/tabs";
  import { preferences } from "$domain/preferences";
  /** The new tab field's menu, kept out of the graph the launcher shares. */
  const loadMenu = () => import("$shared/ui/Menu");
  /** New Note, from the menu or its shortcut: a note starts where notes are open. */
  async function newNote() {
    const profile = tabs.profile()?.id;
    if (!profile) return;
    const page = browserPage.currentPage() === "notes";
    if (!page) toolHost.open("notes");
    const { noteSession } = await import("$domain/notes");
    await noteSession(profile, page ? "page" : "sidebar")?.create();
  }
  // Settings opened from a page lands on the section that page asked for.
  function openSettings() {
    handleNativeSection("settings.section.general");
    void browserPage.open("settings");
  }
  function openAccount(intent: "account" | "credits") {
    askSettings(intent === "credits" ? "credits" : null);
    handleNativeSection("settings.section.account");
    void browserPage.open("settings");
  }
  function openSearchSettings() {
    handleNativeSection("settings.section.search");
    void browserPage.open("settings");
  }
  function openAbout() {
    handleNativeSection("settings.section.about");
    void browserPage.open("settings");
  }
  // The sidebar's own menu stands where the engine would offer Reload.
  onMount(() =>
    installChromeMenu((event) => {
      if (!(event.target instanceof Element) || !event.target.closest(".browser-sidebar")) return;
      const active = tabs.activeTab();
      const page =
        browserPage.currentPage() === null &&
        (active?.content ?? "web") === "web" &&
        (active?.url ?? null) !== null;
      tabs.openChromeMenu(event.clientX, event.clientY, page);
    }),
  );
  onMount(() => {
    let disposed = false;
    let stop: (() => void) | undefined;
    void events.uiCommand
      .listen((event) => {
        if (event.payload === "note.new") void newNote();
        else handleNativeSection(event.payload);
      })
      .then((unsubscribe) => {
        if (disposed) unsubscribe();
        else stop = unsubscribe;
      });
    // A note chosen in the launcher opens where notes already are: the page
    // if it is showing, the sidebar otherwise.
    const noteListener = events.noteOpenRequested.listen(({ payload: { profile, id } }) => {
      if (profile !== tabs.profile()?.id) return;
      const page = browserPage.currentPage() === "notes";
      if (!page) toolHost.open("notes");
      void import("$domain/notes").then(async ({ noteSession }) => {
        if (disposed || tabs.profile()?.id !== profile) return;
        await noteSession(profile, page ? "page" : "sidebar")?.requestOpen(id);
      });
    });
    return () => {
      disposed = true;
      stop?.();
      void noteListener.then((stop) => stop());
    };
  });
  let splitting = $state(false);
  let splitCancel = $state<HTMLButtonElement>();
  let releaseSplit: (() => void) | null = null;
  let splitOrigin: HTMLElement | null = null;
  let splitScope = "";
  let splitGeneration = 0;
  let pendingSplit = $state<{ scope: string; page: string } | null>(null);
  const splitTarget = () =>
    JSON.stringify([tabs.profile()?.id, tabs.activeSpaceId(), tabs.activeId()]);
  const splitContext = () =>
    JSON.stringify([splitTarget(), browserPage.currentPage(), toolHost.activeTool()]);

  function chooseSplit() {
    if (splitting || !tabs.activeId()) return;
    const page = browserPage.currentPage();
    if (page !== null) {
      if (!pendingSplit) {
        pendingSplit = { scope: splitTarget(), page };
        void browserPage.open(null);
      }
      return;
    }
    pendingSplit = null;
    const active = document.activeElement;
    splitOrigin =
      active instanceof HTMLElement && active.matches("button, input, textarea, select, a[href]")
        ? active
        : null;
    splitScope = splitContext();
    releaseSplit = expandBriefly({ fullColumn: true });
    splitting = true;
    const generation = ++splitGeneration;
    void tick().then(() => {
      if (splitting && generation === splitGeneration && document.hasFocus())
        splitCancel?.focus({ preventScroll: true });
    });
  }

  function finishSplit(restoreFocus = true) {
    splitting = false;
    releaseSplit?.();
    releaseSplit = null;
    const origin = splitOrigin;
    splitOrigin = null;
    const generation = ++splitGeneration;
    if (restoreFocus)
      void tick().then(() => {
        if (
          generation === splitGeneration &&
          document.hasFocus() &&
          origin?.isConnected &&
          !origin.closest("[hidden], [inert]") &&
          !origin.matches(":disabled") &&
          origin.getClientRects().length > 0
        )
          origin.focus({ preventScroll: true });
      });
  }

  function escapeSplit(event: KeyboardEvent) {
    if (
      (!splitting && pendingSplit === null) ||
      event.key !== "Escape" ||
      event.defaultPrevented ||
      event.isComposing ||
      event.keyCode === 229
    )
      return;
    event.preventDefault();
    event.stopPropagation();
    pendingSplit = null;
    if (splitting) finishSplit();
  }

  $effect(() => {
    const scope = splitContext();
    if (splitting && scope !== splitScope) untrack(() => finishSplit(false));
  });
  $effect(() => {
    const pending = pendingSplit;
    const page = browserPage.currentPage();
    const target = splitTarget();
    const failed = browserPage.navigationFailed();
    if (!pending) return;
    if (pending.scope !== target || failed || (page !== null && page !== pending.page))
      pendingSplit = null;
    else if (page === null) untrack(chooseSplit);
  });
  onDestroy(() => {
    splitGeneration++;
    releaseSplit?.();
  });
  let inWork = $derived(browserPage.currentPage() === "work");
  // Settings stands beside the rail the way a tool panel does.
  let paneled = $derived(
    toolHost.activeTool() !== null || browserPage.currentPage() === "settings",
  );
  // A tool in full keeps the same rail beside its page, under the window's
  // own head, as Work does.
  let toolPage = $derived(browserPage.toolPage());
  let besideRail = $derived(paneled || toolPage);
  let incognito = $derived(tabs.profile()?.kind === "incognito");
  // The column's body settles in only when the environment changes, never on launch.
  let modeSwitched = $state(false);
  let shownMode: boolean | null = null;
  $effect(() => {
    const next = inWork;
    untrack(() => {
      if (shownMode !== null && shownMode !== next) modeSwitched = true;
      shownMode = next;
    });
  });

  // Kept sites fill the row beside the tool shelf first; the rest stack in
  // rows of even columns above it. The floor is the narrowest a tile may get
  // before a row gives one up; the lead is the shelf, its rule and their gaps
  // (--dock-tile, --dock-shelf-gap), which the row beside it does not have.
  const TILE_FLOOR = 48;
  const TILE_GAP = 6;
  const SHELF_LEAD = 65;
  let sitesWidth = $state(0);
  // Until the row has been measured, the column's own width stands in for
  // it, so the first frame is already split the way the measured one will be.
  let besideRoom = $derived(sitesWidth || Math.max(0, sidebarWidth() - SHELF_LEAD));
  let beside = $derived(Math.max(1, Math.floor((besideRoom + TILE_GAP) / (TILE_FLOOR + TILE_GAP))));
  let dockColumns = $derived(
    Math.max(1, Math.floor((besideRoom + SHELF_LEAD + TILE_GAP) / (TILE_FLOOR + TILE_GAP))),
  );

  // The current tab's plate travels to the next current tab. Measured before
  // the change lands and played after it, across every list in the column.
  // Another space's list is a different sheet, so a plate never crosses to it:
  // the new space simply shows its own current tab.
  let shownActive: string | null = null;
  let shownSpace: string | null = null;
  let glideFrom: ReturnType<typeof selectionGlide.capture> = null;
  $effect.pre(() => {
    const next = tabs.activeId();
    const space = tabs.activeSpaceId();
    untrack(() => {
      if (next === shownActive) return;
      const origin = selectionGlide.capture(shownActive);
      glideFrom = space === shownSpace ? origin : null;
    });
  });
  $effect(() => {
    const next = tabs.activeId();
    const space = tabs.activeSpaceId();
    untrack(() => {
      if (next === shownActive) {
        shownSpace = space;
        return;
      }
      selectionGlide.play(glideFrom, next);
      glideFrom = null;
      shownActive = next;
      shownSpace = space;
    });
  });
  let tree = $derived(sidebarTree(tabs.sidebarNodes(), tabs.tabs()));
  let keptBeside = $derived(tree.favorites.slice(0, beside));
  let keptAbove = $derived(tree.favorites.slice(beside));
  // The rail shows one flat list. Folders and split grouping are shapes that
  // need labels, so they stay in the expanded body.
  let railTabs = $derived(
    tabs.tabs().filter((tab) => !railEssentials.some((essential) => essential.id === tab.id)),
  );
  let railEssentials = $derived(
    tree.favorites.flatMap((entry) => (entry.kind === "tab" ? [entry.tab] : [])),
  );
  // Beside a tool the rail keeps only the current tab; the switcher holds the rest.
  let railCurrent = $derived(railTabs.filter((tab) => tab.id === tabs.activeId()));
  const openSwitcher = () => void commands.tabSwitcherOpen().catch(() => false);
  let railClosable = $derived(
    new Set(tree.today.flatMap((entry) => (entry.kind === "tab" ? [entry.tab.id] : []))),
  );

  function linkCopied(copied: boolean) {
    if (copied) notices.show(m.notice_link_copied());
  }

  // Loaded when a command first asks to clear a site's data, then kept: the
  // dialog closes itself, and a native modal must never be removed while open.
  let ClearSiteData = $state.raw<Component | null>(null);
  $effect(() => {
    if (clearRequest.pending() && !untrack(() => ClearSiteData))
      void loadClearSiteData().then((module) => (ClearSiteData = module.default));
  });

  let handledCommand = 0;
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;
    untrack(() => {
      if (command.id === "split.choose") chooseSplit();
      if (command.id === "tab.copyLink") void tabs.copyMenuTargetLink().then(linkCopied);
      if (command.id === "page.copyLink") void tabs.copyActiveLink().then(linkCopied);
      if (command.id === "tab.clearSiteData") clearRequest.ask(tabs.takeMenuTargetUrl());
      if (command.id === "page.clearSiteData") clearRequest.ask(tabs.activeTab()?.url);
      if (command.id === "find.show") findInPage.show(tabs.activeId());
      if (command.id === "find.next") findInPage.step(true, tabs.activeId());
      if (command.id === "find.previous") findInPage.step(false, tabs.activeId());
      if (command.id.startsWith("bookmark.added=")) {
        bookmarkReveal.request(command.id.slice("bookmark.added=".length));
        toolHost.open("bookmarks");
      }
      if (command.id === "extensions.manage") void browserPage.open("extensions");
      chooseFromButtonMenu(command.id, () => void browserPage.open("extensions"));
      if (command.id === "protection.site") void toggleSiteProtection();
      if (command.id === "protection.hide") void hideElements();
      if (command.id.startsWith("focus.shut="))
        notices.show(
          m.focus_shut_notice({ site: command.id.slice("focus.shut=".length) }),
          "focus",
        );
      if (command.id === "focus.alert=finished") notices.show(m.focus_done_title(), "focus");
      if (command.id === "focus.alert=break") notices.show(m.focus_break_title(), "focus");
      if (command.id === "focus.alert=focus") notices.show(m.focus_back_title(), "focus");
    });
  });
  // A load started from the new tab keeps it on screen until the page
  // commits, so the content pane never empties between the two.
  let newTabLoad = $state<string | null>(null);
  let newTabShown = $derived.by(() => {
    const tab = tabs.activeTab();
    if (!tab || tab.url || (tab.content ?? "web") !== "web") return false;
    // A first load that failed stands in the pane instead, and the sky's
    // glass over the window would wash it out.
    if (failedPane(tab)) return false;
    return browserPage.currentPage() === null && (!tab.loading || newTabLoad === tab.id);
  });
  // Beside a new tab the window, whatever it is made of, takes on the
  // sky's light; it gives it back as a page arrives. The Folio page owns
  // its own ground now, so the sky's glass stays off in every case.
  let skyShown = false;

  $effect(() => {
    const tab = tabs.activeTab();
    const idle = !!tab && !tab.url && !tab.loading && (tab.content ?? "web") === "web";
    untrack(() => {
      if (idle) newTabLoad = tab.id;
      else if (!tab || tab.url || tab.id !== newTabLoad) newTabLoad = null;
    });
  });
  // A tab with nothing to show (a first load that failed, a restored page
  // that did not load, a crash it could not recover from, a page the engine
  // replaced with an empty error document) says why in its pane.
  function failedPane(tab: TabView): boolean {
    if (!tab.failure) return false;
    if (tab.failure.covers_page) return true;
    return !tab.loading && (!tab.url || tab.availability?.state === "sleeping");
  }
  // A load that failed over a page still showing leaves that page in place;
  // a notice says the new address did not open.
  let failureNoticed: string | null = null;
  $effect(() => {
    const tab = tabs.activeTab();
    const failure = tab?.failure;
    const key =
      failure && tab.url && !failedPane(tab) ? `${tab.id} ${failure.url} ${failure.reason}` : null;
    untrack(() => {
      if (key === null || key === failureNoticed) return;
      failureNoticed = key;
      let host = failure?.url ?? "";
      try {
        host = new URL(host).host || host;
      } catch {
        // The address is shown as given.
      }
      notices.show(m.navigation_error_notice({ host }));
    });
  });
  // A search belongs to the page it runs in; moving to another page ends it.
  $effect(() => {
    const active = tabs.activeId();
    untrack(() => {
      if (findInPage.isOpen() && findInPage.searching() !== active) findInPage.hide();
    });
  });
  let sidebarBody = $state<ReturnType<typeof SidebarBody>>();
  function selectEssential(id: string) {
    sidebarBody?.clearSelection();
    selectTab(id);
  }
  function selectTab(id: string) {
    if (splitting) {
      if (id === tabs.activeId()) return;
      tabs.split(id);
      finishSplit();
      return;
    }
    // In Work a tab opens over the canvas; the work stays where it is.
    if (inWork) requestTab(id);
    else tabs.activate(id);
  }

  // The horizontal layout: the strip carries the tabs in every environment,
  // so choosing one leaves the internal page it was opened over, the way a
  // tab click leaves a settings page in a conventional browser.
  let horizontal = $derived(tabLayout.isHorizontal());
  function selectTopTab(id: string) {
    if (splitting) {
      if (id === tabs.activeId()) return;
      tabs.split(id);
      finishSplit();
      return;
    }
    if (inWork) requestTab(id);
    else {
      if (browserPage.currentPage() !== null) void browserPage.open(null);
      tabs.activate(id);
    }
  }

  // A panel hanging from the band is cut over the page while it is out;
  // native raises the chrome there instead of tiling content under a taller
  // band. Each panel tells the layout its own element, and its owner keeps a
  // late close from lowering a newer panel's cut.
  const shelfPanel = {};
  const utilityPanel = {};
  let band = $state<HTMLElement>();
  $effect(() => {
    const element = band;
    if (!element) return;
    tabLayout.attach(element);
    return () => tabLayout.detach(element);
  });

  // In the horizontal layout the sidebar is a card a tool asks for, and
  // nothing else: Settings is a page in the stage, spaces are switched from
  // the strip, and what the page needs the person for arrives as a native
  // prompt or a notice on the stage — never as this panel opening itself.
  // It never takes part in the window's width while it is away.
  let cardShown = $derived(horizontal && toolHost.activeTool() !== null);

  /** The wide menu's tabs row: the tabs already stand in the strip, so the
   *  choice puts the keyboard on the active one instead of opening a panel. */
  function focusActiveTab() {
    const id = tabs.activeId();
    if (!id) return;
    document
      .querySelector<HTMLElement>(`[data-zephium-tab-id="${CSS.escape(id)}"] button`)
      ?.focus();
  }

  // Closing the card leaves what it was showing: a tool closes.
  function closeCard() {
    if (toolHost.activeTool() !== null) toolHost.close();
  }

  // A press outside the card and outside the band that asks for it puts it
  // away. A press on the page itself never reaches this document, and does
  // not put a tool away: the page is what the tool is reading.
  $effect(() => {
    if (!horizontal || !cardShown) return;
    const outside = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (document.querySelector(".browser-sidebar")?.contains(target)) return;
      if (target instanceof Element && target.closest("[data-top-chrome]")) return;
      // The internal page the card opened (Settings, a tool) stands in the
      // stage, not in the card: presses on it are presses on the card's own
      // content, not away from it.
      if (target instanceof Element && target.closest(".internal-stage")) return;
      // Menu popups are portalled to the body (Select, Menu): their rows are
      // outside every container above, but a choice there belongs to the
      // control that opened them, not away from the card.
      if (target instanceof Element && target.closest(".ui-menu")) return;
      closeCard();
    };
    window.addEventListener("pointerdown", outside, true);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
    };
  });

  // Escape puts the card away, unless a panel inside it or a field being
  // typed in takes the key first.
  function escapeCard(event: KeyboardEvent) {
    if (
      !horizontal ||
      !cardShown ||
      event.key !== "Escape" ||
      event.defaultPrevented ||
      event.isComposing ||
      event.keyCode === 229
    )
      return;
    const active = document.activeElement;
    if (
      active instanceof HTMLElement &&
      (active.isContentEditable ||
        active instanceof HTMLInputElement ||
        active instanceof HTMLTextAreaElement) &&
      active.closest(".browser-sidebar, [data-top-chrome], .internal-stage")
    )
      return;
    // A panel hanging from the band or the card takes the key itself: the
    // capture listener runs before its own handler, so the card must not
    // close the panel and the card under it in one press.
    if (
      document.querySelector(".ui-disclosure-panel[data-open='true'], .ui-menu[data-state='open']")
    )
      return;
    event.preventDefault();
    event.stopPropagation();
    closeCard();
  }
</script>

<svelte:window
  onkeydowncapture={(event) => {
    escapeSplit(event);
    escapeCard(event);
  }}
/>

<!-- The player of a tab playing behind the page in front; its code loads the
     first time there is one. -->
{#snippet player(
  compact: boolean,
)}{#if mediaPlayer.view()}{#await loadMediaPlayer() then { default: MediaPlayer }}<MediaPlayer
        {compact}
      />{/await}{/if}{/snippet}

<!-- What the column carries that is not tabs, for the card a tool opens in
     the horizontal layout: the foot's notices that have no surface in the
     band. Spaces live in the strip's switcher, prompts arrive natively,
     and transient notices ride the stage — none of them opens this card.
     The strip above holds the tabs themselves. -->
{#snippet topCardBody()}<UpdateNotice view="cards" />
  <PrivateReturn />
  {@render player(false)}{/snippet}

{#snippet settingsStageNav()}<SettingsNavigation />{/snippet}

<!-- The chrome view starts at the window's corner in every shape and draws
     the gutter itself, which stays a place to drag the window by. -->
{#snippet layoutControls()}
  <button
    type="button"
    class="band-action"
    title={m.pref_tabs_layout()}
    aria-label={m.pref_tabs_layout()}
    onclick={() => void preferences.set("ui.tab-layout", horizontal ? "vertical" : "horizontal")}
    oncontextmenu={(event) => {
      const trigger = document.querySelector<HTMLButtonElement>(
        horizontal ? ".strip-leading .rail-spaces" : ".browser-sidebar .space-chip",
      );
      if (trigger) {
        event.preventDefault();
        trigger.click();
      }
    }}
  >
    <Icon icon={SidebarLeftIcon} size={16} /></button
  >
  {#if !horizontal}<button
      type="button"
      class="band-action"
      aria-label={m.native_toggle_sidebar()}
      onclick={toggleMode}
      ><Icon icon={isHidden() ? ArrowRight01Icon : ArrowLeft01Icon} size={16} /></button
    >{/if}
  {#if !incognito && preferences.enabled("work")}<button
      class="band-action"
      type="button"
      aria-pressed={inWork}
      aria-label={m.mode_work()}
      onclick={() => void browserPage.open(inWork ? null : "work")}
      ><Icon icon={Briefcase02Icon} size={16} /></button
    >{/if}
{/snippet}
{#snippet endControls()}
  <button class="band-action" type="button" aria-label={m.open_tabs()} onclick={openSwitcher}
    ><Icon icon={ListViewIcon} size={16} /></button
  >
  {#if !incognito}<ToolShelf
      compact
      roomy
      menu
      ontabs={focusActiveTab}
      onPanelOpen={(panel) => tabLayout.showPanel(shelfPanel, panel)}
      onPanelClose={() => tabLayout.hidePanel(shelfPanel)}
    />{/if}
{/snippet}
<div
  class="shell flex h-screen w-screen flex-col p-2"
  data-tauri-drag-region
  class:pb-0={inWork}
  data-caption={IS_WINDOWS || undefined}
  data-tab-layout={horizontal ? "top" : "sidebar"}
  data-zephium-active-tab={tabs.activeId() ?? ""}
  data-zephium-surface={browserPage.currentPage() ?? "browse"}
  data-private={incognito || undefined}
>
  {#if !newTabImage()}<SkyLight shown={skyShown} />{/if}
  <!-- The top band: tabs across the top, the address row under them. Its
         measured bottom edge is the height native tiles the page below. -->
  <div class="top-chrome" data-top-chrome data-tauri-drag-region bind:this={band}>
    {#if horizontal}<TabStrip
        pinned={tree.pinned}
        favorites={tree.favorites}
        today={tree.today}
        {splitting}
        onSelect={selectTopTab}
      >
        {#snippet leading()}{@render layoutControls()}{/snippet}
        {#snippet trailing()}{@render endControls()}{/snippet}
        {#snippet essentialTile(props)}<EssentialTile {...props} />{/snippet}
      </TabStrip>{/if}
    <div
      class="address-row"
      class:vertical={!horizontal}
      class:mac={!horizontal && IS_MAC}
      data-tauri-drag-region
    >
      {#if !horizontal}{@render layoutControls()}{/if}
      <NavControls />
      <div class="address-grow">
        <AddressField compact={false} sidebarVisible={true} bottomGap={false}>
          {#snippet trailing(page)}
            <UtilityTray
              label={page === null
                ? m.utilities()
                : page.warning
                  ? m.site_info_label_status({ status: page.warning })
                  : m.site_info_label()}
              warning={page?.warning}
              onopen={(panel) => tabLayout.showPanel(utilityPanel, panel)}
              onclose={() => tabLayout.hidePanel(utilityPanel)}
            >
              {#snippet children(open)}
                {#snippet siteHead(name: string | null, control?: Snippet)}
                  <SiteHead {page} label={name}>{@render control?.()}</SiteHead>
                {/snippet}
                <BlockerShield {open} head={page ? siteHead : undefined} />
                <ExtensionsSection />
                <SiteDetails {page} {open} />
              {/snippet}
            </UtilityTray>
          {/snippet}
        </AddressField>
      </div>
      {#if !incognito}<div class="band-actions">
          <button
            type="button"
            class="band-action"
            aria-label={m.tool_bookmarks()}
            onclick={() => toolHost.open("bookmarks")}
            ><Icon icon={Bookmark02Icon} size={16} /></button
          >
          <button
            type="button"
            class="band-action"
            aria-label={m.menu_downloads()}
            onclick={() => toolHost.open("downloads")}
            ><Icon icon={Download04Icon} size={16} /></button
          >
        </div>{/if}
      {#if !horizontal}{@render endControls()}{/if}
      {#if horizontal && splitting}<div class="flex shrink-0 items-center gap-1">
          <p class="text-[12px] text-accent" aria-live="polite">{m.choose_split()}</p>
          <Button variant="ghost" bind:ref={splitCancel} onclick={() => finishSplit()}
            >{m.action_cancel()}</Button
          >
        </div>{/if}
      {#if horizontal && tabs.profile()?.id && !inWork}<DownloadPulse
          profile={tabs.profile()!.id}
        />{/if}
      {#if horizontal}<UpdateNotice view="glyph" onabout={openAbout} /><PrivateReturn
          compact
        />{/if}
    </div>
  </div>
  <div class="body-row top-body">
    <Sidebar bandNavigation topBar={horizontal} cardOut={cardShown}
      >{#snippet browserBody(compact)}
        {#if horizontal}{@render topCardBody()}
        {:else}{#if compact && !inWork}<StoreInstallRail />{/if}
          <!-- One column in both environments: only what it lists changes, and the
           new list settles in where the old one was. -->
          {#key inWork}<div class="sidebar-mode-body" data-arriving={modeSwitched}>
              {#if compact}
                <TabRail
                  entries={besideRail && !inWork ? railCurrent : railTabs}
                  closable={railClosable}
                  onSelect={selectTab}
                  switcher={besideRail && !inWork ? openSwitcher : undefined}
                  spaces={!inWork}
                  roomy={besideRail || inWork}
                />
              {:else}
                <!-- Work floats its page over the whole window, sidebar included. -->
                {#if !inWork}<SidebarPagePermission />{/if}

                <HidingBar />
                {#if splitting}<div class="flex shrink-0 items-center gap-1 px-3 pb-1">
                    <p class="flex-1 text-[12px] text-accent" aria-live="polite">
                      {m.choose_split()}
                    </p>
                    <Button variant="ghost" bind:ref={splitCancel} onclick={() => finishSplit()}
                      >{m.action_cancel()}</Button
                    >
                  </div>{/if}
                <SidebarBody
                  bind:this={sidebarBody}
                  pinned={tree.pinned}
                  today={tree.today}
                  {splitting}
                  onSelect={selectTab}
                >
                  {#snippet extras()}<PinnedExtensions />{/snippet}
                </SidebarBody>
                <!-- Brief notices and downloads sit at the foot of the column, by the dock. -->
                <SidebarNotice />
                {#if tabs.profile()?.id}<DownloadStatus
                    profile={tabs.profile()!.id}
                    onopen={() => toolHost.open("downloads")}
                  />{/if}
                <UpdateNotice view="cards" />
                <PrivateReturn />
                {@render player(false)}
              {/if}
            </div>{/key}{/if}
      {/snippet}{#snippet dock(
        compact,
      )}{#snippet accountFoot()}{#await loadAccountButton() then { default: AccountButton }}<AccountButton
              name={tabs.profile()?.name ?? ""}
            />{/await}{/snippet}{#if horizontal}<PrivateReturn
            compact
          />{:else if compact && incognito}{@render player(true)}<PrivateBar
            compact
          />{:else if compact}{@render player(
            true,
          )}{#if tabs.profile()?.id && !inWork}<DownloadPulse
              profile={tabs.profile()?.id ?? ""}
            />{/if}<PrivateReturn compact /><UpdateNotice view="glyph" onabout={openAbout} /><Dock
            compact
            roomy={besideRail}
            tools={!inWork}
            foot={inWork ? accountFoot : undefined}
          >
            {#snippet sites()}<EssentialsRail
                entries={railEssentials}
                onSelect={selectTab}
              />{/snippet}
          </Dock>{:else if incognito}
          <!-- A private window keeps nothing, so it has no tools or kept sites;
             its foot names the scope and closes it. -->
          <PrivateBar />{:else}<Dock>
            {#snippet above()}
              <div
                class="dock-sites"
                data-essentials-drop
                data-over={tabDrag.overEssentials()}
                hidden={keptAbove.length === 0}
              >
                <TabList
                  entries={keptAbove}
                  section="favorites"
                  variant="essentials"
                  columns={dockColumns}
                  label={m.essentials()}
                  {splitting}
                  onSelect={selectEssential}
                  >{#snippet essentialTile(props)}<EssentialTile {...props} />{/snippet}</TabList
                >
              </div>
            {/snippet}
            {#snippet sites()}
              <div
                class="dock-sites"
                bind:clientWidth={sitesWidth}
                data-essentials-drop
                data-over={tabDrag.overEssentials()}
                data-empty={tree.favorites.length === 0}
              >
                {#if tree.favorites.length === 0}<span class="dock-sites-hint"
                    >{m.essential_drop_hint()}</span
                  >{/if}
                <TabList
                  entries={keptBeside}
                  section="favorites"
                  variant="essentials"
                  label={m.essentials()}
                  {splitting}
                  onSelect={selectEssential}
                  >{#snippet essentialTile(props)}<EssentialTile {...props} />{/snippet}</TabList
                >
              </div>
              {#if tabDrag.moveFailed()}<p class="sidebar-move-error" role="alert">
                  {m.essential_move_failed()}
                </p>{/if}
            {/snippet}
          </Dock>{/if}{/snippet}{#snippet settingsNavigation()}<SettingsNavigation
        />{/snippet}{#snippet toolPanel(kind)}<LazyView
          loader={loadToolSlot}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View
              tool={kind}
              profile={tabs.profile()?.id ?? "unbound"}
              onclose={toolHost.close}
            />{/snippet}</LazyView
        >{/snippet}</Sidebar
    >
    <div class="stage-column">
      {#if browserPage.navigationFailed()}<div class="navigation-error" role="alert">
          {m.browser_nav_failed()}
        </div>{/if}
      {#if horizontal}<div class="stage-notices"><SidebarNotice /><HidingBar /></div>{/if}
      {#if focus.cover() !== null && browserPage.currentPage() === null}
        <!-- Focus shuts the site this tab shows; native has taken the page off
         the stage, so this stands where it was. -->
        <main class="internal-stage">
          <div class="stage-page">
            <LazyView
              loader={loadFocusCover}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
              >{#snippet children(View)}<View site={focus.cover() ?? ""} />{/snippet}</LazyView
            >
          </div>
        </main>
      {:else if (tabs.activeTab()?.availability?.state === "waiting_for_capacity" || tabs.activeTab()?.availability?.state === "blocked_by_capacity") && browserPage.currentPage() === null}
        {@const capacityTab = tabs.activeTab()}
        <main class="internal-stage">
          {#if capacityTab}<LazyView
              loader={loadTabCapacityState}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
              >{#snippet children(View)}<View tab={capacityTab} />{/snippet}</LazyView
            >{/if}
        </main>
      {:else if tabs.activeTab() && failedPane(tabs.activeTab()!) && browserPage.currentPage() === null}
        {@const failedTab = tabs.activeTab()}
        {@const failure = failedTab?.failure}
        <!-- A page that could not be shown: the pane says why instead of staying blank. -->
        <main class="min-w-0 flex-1" class:ps-2={!horizontal}>
          <div class="content-pane h-full w-full overflow-hidden">
            {#if failedTab && failure}<LazyView
                loader={loadNavigationError}
                loadingLabel={m.surface_loading()}
                failureLabel={m.surface_render_failed()}
                retryLabel={m.surface_retry()}
                >{#snippet children(View)}<View tab={failedTab} {failure} />{/snippet}</LazyView
              >{/if}
          </div>
        </main>
      {:else if newTabShown}
        <!--
      A tab opened straight to an address is loading before it has a URL; it
      goes to its page rather than flashing the new tab first.
      Occupies exactly the rect a content WebView would, so moving between a
      page and the new tab never changes the window's shape. The inline start
      inset matches the core layout gap between chrome and content.
    -->
        <main class="min-w-0 flex-1" class:ps-2={!horizontal} data-zephium-new-tab>
          <!-- New Tab paints its own ground, so its dock can open onto the frame. -->
          <div class="content-pane h-full w-full overflow-hidden" data-ground="own">
            <LazyView
              loader={loadNewTab}
              loadingLabel={m.surface_loading()}
              failureLabel={m.surface_render_failed()}
              retryLabel={m.surface_retry()}
              >{#snippet children(NewTab)}<NewTab
                  oncustomize={openSettings}
                  onaccount={openAccount}
                  ontasks={() => void browserPage.open("tasks")}
                  ontime={() => void browserPage.open("time")}
                  >{#snippet search()}{#key tabs.activeId()}<LazyView
                        loader={loadNewTabSearch}
                        loadingLabel={m.surface_loading()}
                        failureLabel={m.surface_render_failed()}
                        retryLabel={m.surface_retry()}
                        >{#snippet children(Search)}<Search
                            tabId={tabs.activeId()}
                            {loadMenu}
                            onsettings={openSearchSettings}
                          />{/snippet}</LazyView
                      >{/key}{/snippet}</NewTab
                >{/snippet}</LazyView
            >
          </div>
        </main>
      {/if}
      {#if browserPage.currentPage() !== null}
        <main class="internal-stage">
          <!-- Each destination arrives as its own page: the ground settles in
           while its content rises onto it. -->
          {#key browserPage.currentPage()}<div
              class="stage-page"
              data-page={browserPage.currentPage()}
            >
              <RenderBoundary title={m.surface_render_failed()} retryLabel={m.surface_retry()}>
                {#if browserPage.currentPage() === "settings"}
                  <div class="settings-stage">
                    {#if horizontal}
                      <div class="settings-stage-nav">{@render settingsStageNav()}</div>
                    {/if}
                    <div class="settings-stage-content">
                      <LazyView
                        loader={loadSettings}
                        loadingLabel={m.surface_loading()}
                        failureLabel={m.surface_render_failed()}
                        retryLabel={m.surface_retry()}
                        >{#snippet children(View)}<View />{/snippet}</LazyView
                      >
                    </div>
                  </div>
                {:else if browserPage.currentPage() === "extensions"}
                  <LazyView
                    loader={loadWebExtensionManager}
                    loadingLabel={m.surface_loading()}
                    failureLabel={m.surface_render_failed()}
                    retryLabel={m.surface_retry()}
                    >{#snippet children(View)}<View />{/snippet}</LazyView
                  >
                {:else if browserPage.currentPage() === "work"}
                  {#key tabs.profile()?.id}<LazyView
                      loader={loadWorkWorkspace}
                      loadingLabel={m.surface_loading()}
                      failureLabel={m.surface_render_failed()}
                      retryLabel={m.surface_retry()}
                      >{#snippet children(View)}<View />{/snippet}</LazyView
                    >{/key}
                {:else if browserPage.currentPage() === "notes"}
                  {#key tabs.profile()?.id}<LazyView
                      loader={loadNotesPage}
                      loadingLabel={m.surface_loading()}
                      failureLabel={m.surface_render_failed()}
                      retryLabel={m.surface_retry()}
                      >{#snippet children(View)}<View
                          profile={tabs.profile()?.id ?? ""}
                          onclose={() => void browserPage.close()}
                        />{/snippet}</LazyView
                    >{/key}
                {:else if browserPage.currentPage() === "tasks"}
                  <LazyView
                    loader={loadTasksPage}
                    loadingLabel={m.surface_loading()}
                    failureLabel={m.surface_render_failed()}
                    retryLabel={m.surface_retry()}
                    >{#snippet children(View)}<View />{/snippet}</LazyView
                  >
                {:else if browserPage.currentPage() === "time"}
                  {#key tabs.profile()?.id}<LazyView
                      loader={loadTimePage}
                      loadingLabel={m.surface_loading()}
                      failureLabel={m.surface_render_failed()}
                      retryLabel={m.surface_retry()}
                      >{#snippet children(View)}<View />{/snippet}</LazyView
                    >{/key}
                {:else if browserPage.currentPage() === "history"}
                  <LazyView
                    loader={loadHistoryPage}
                    loadingLabel={m.surface_loading()}
                    failureLabel={m.surface_render_failed()}
                    retryLabel={m.surface_retry()}
                    >{#snippet children(View)}<View />{/snippet}</LazyView
                  >
                {:else if browserPage.currentPage() === "source"}
                  {#key tabs.activeId()}<LazyView
                      loader={loadSourcePage}
                      loadingLabel={m.surface_loading()}
                      failureLabel={m.surface_render_failed()}
                      retryLabel={m.surface_retry()}
                      >{#snippet children(View)}<View
                          tab={tabs.activeId() ?? ""}
                        />{/snippet}</LazyView
                    >{/key}
                {:else}
                  <LazyView
                    loader={loadLibraryPage}
                    loadingLabel={m.surface_loading()}
                    failureLabel={m.surface_render_failed()}
                    retryLabel={m.surface_retry()}
                    >{#snippet children(View)}<View kind="downloads" />{/snippet}</LazyView
                  >{/if}
              </RenderBoundary>
            </div>{/key}
        </main>
      {/if}
    </div>
  </div>
</div>
{#if ClearSiteData}<ClearSiteData />{/if}

<style>
  .body-row {
    display: flex;
    flex: 1;
    min-width: 0;
    min-height: 0;
  }

  /* Under the top band, the stage keeps the layout's own gap below it, the
     same gap native leaves between the band and the content rect. */
  .body-row.top-body {
    margin-block-start: var(--g);
  }

  /* The top band starts 4px from the window's top edge, not at the shell's
     full padding: the strip's own 2px and the header's 4px are one measure. */
  .shell[data-tab-layout="sidebar"]:not(.pb-0) {
    padding-bottom: var(--g);
  }
  .shell[data-tab-layout="sidebar"] {
    padding-inline-start: var(--g);
    padding-top: var(--g);
    --sidebar-row-gap: var(--g);
  }
  .shell[data-tab-layout="top"] {
    padding-top: 4px;
  }

  .top-chrome {
    display: flex;
    flex: none;
    flex-direction: column;
    min-width: 0;
    gap: var(--g);
  }

  .address-row {
    display: flex;
    align-items: center;
    height: calc(var(--u) + 2px);
    gap: 4px;
    min-width: 0;
    padding-inline: 0;
  }

  .band-actions {
    display: flex;
    flex: none;
    min-width: calc(3 * var(--u));
    justify-content: flex-end;
  }
  .band-action {
    height: var(--u);
    width: var(--u);
    flex: none;
    display: grid;
    place-items: center;
    border-radius: var(--radius-row);
    color: var(--color-text);
  }
  .band-action:hover,
  .band-action[aria-pressed="true"] {
    background: var(--color-fill-hover);
  }
  .band-action:active {
    scale: 0.95;
  }
  .vertical.mac {
    padding-inline-start: var(--traffic-light-inset);
  }
  .shell[data-caption] .vertical {
    /* Leave 139px after the profile for the three 44px native controls
       and their 3px outer insets. */
    padding-inline: 4px 127px;
  }
  .address-grow {
    margin-inline: 6px;
    flex: 1;
    min-width: 0;
  }

  .stage-column {
    position: relative;
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  /* Notices that used to ride the card in the horizontal layout stand on
     the stage instead: reading them never opens a panel. */
  .stage-notices {
    position: absolute;
    inset-block-start: 0;
    inset-inline-start: 0;
    z-index: 30;
    display: flex;
    flex-direction: column;
    max-inline-size: min(420px, calc(100% - 16px));
    pointer-events: none;
  }

  .stage-notices :global(.notice) {
    pointer-events: auto;
  }

  .stage-column > :global(main) {
    flex: 1;
    min-height: 0;
  }

  /* Settings in the horizontal layout is one page in the stage: its
     navigation stands in the page's own rail beside the content, the way
     the column stands beside it vertically — never a card over the page. */
  .settings-stage {
    display: flex;
    height: 100%;
    min-height: 0;
  }

  .settings-stage-nav {
    display: flex;
    flex: none;
    flex-direction: column;
    width: 272px;
    min-height: 0;
    overflow-y: auto;

    /* The column's own ground, as the vertical sidebar stands on the
       window's chrome colour — lighter graphite than the page it serves. */
    background: var(--color-chrome);
  }

  .settings-stage-content {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  /* One surface, not a card beside a rail: the stage's inline gutter would
     leave a sky strip left of the navigation, and the content shell's own
     start corners would notch into the seam at top and bottom. */
  :global(.shell[data-tab-layout="top"]) .internal-stage:has(> .stage-page > .settings-stage) {
    padding-inline-start: 0;
  }

  :global(.shell[data-tab-layout="top"]) .settings-stage :global(.settings-shell) {
    border-start-start-radius: 0;
    border-end-start-radius: 0;
  }

  .sidebar-mode-body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }

  .sidebar-mode-body[data-arriving="true"] {
    /* Release the opacity backdrop root after entry so descendant menus can blur. */
    animation: mode-body-in var(--motion-slow) var(--ease-emphasized) backwards;
  }

  @keyframes mode-body-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }
</style>
