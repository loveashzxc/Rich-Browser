<script lang="ts">
  const loadWorkWorkspace = () => import("./WorkWorkspace.svelte");
  // Dynamic like the panel's own path to Notes, so the feature's entry is
  // never a startup request.
  const loadNotesPage = () => import("$features/notes").then((notes) => notes.loadNotesPage());
  const loadPagePasswords = () =>
    import("$features/passwords").then((passwords) => passwords.loadPagePasswords());
  const loadFieldPasswords = () =>
    import("$features/passwords").then((passwords) => passwords.loadFieldPasswords());
  import LazyView from "$shared/ui/LazyView";
  import { commands, type ReleaseView, type TabView } from "$shared/ipc/bindings";
  import { newTabImage } from "$session/newtab-background.svelte";
  import { folio } from "$domain/appearance";
  import SkyLight from "./SkyLight.svelte";
  import RenderBoundary from "$shared/ui/RenderBoundary";
  import {
    loadClearSiteData,
    loadOldPasswordsQuestion,
    loadSettings,
    loadAppearance,
  } from "$features/settings";
  import { EssentialTile } from "$features/essentials";
  import { AddressField, NavControls, SiteDetails, SiteHead, findInPage } from "$features/address";
  import { SidebarPagePermission } from "$features/permissions";
  import { Dock, ToolShelf } from "$features/dock";
  import { DownloadSession } from "$domain/downloads";
  import { DownloadPulse, DownloadStatus } from "$features/downloads";
  import { loadMediaPlayer } from "$features/media";
  import { mediaPlayer } from "$domain/media-player";
  import { pagePasswords } from "$domain/page-passwords";
  import { UpdateNotice, updateNotices, loadRelease } from "$features/updates";
  import { EssentialsRail } from "$features/essentials";
  import { chooseFromButtonMenu, PinnedExtensions } from "$features/extensions";
  import { loadWebExtensionManager } from "$features/webext";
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
  import { clearRequest, oldPasswords } from "$domain/site-data";
  import { BlockerShield, HidingBar, hideElements, toggleSiteProtection } from "$features/blocker";

  import { onDestroy, onMount, tick } from "svelte";
  import Button from "$shared/ui/Button";
  import { events } from "$shared/ipc/native-events";
  import { handleNativeSection } from "$features/settings";
  import { loadAccountDot, loadAccountMenu } from "$features/account";
  import * as m from "$shared/i18n/messages";
  import { surface as browserPage } from "$domain/surface";
  import { webext } from "$domain/webext";
  import {
    loadExtensionsPanel,
    loadOpenTabsPanel,
    loadPerformancePanel,
    loadToolSlot,
  } from "$features/tools";
  import * as toolHost from "$session/tools.svelte";
  import * as notices from "$session/notice.svelte";
  import { SettingsNavigation } from "$features/settings";
  import { loadLibraryPage } from "$features/library";
  import { loadHistoryPage } from "$features/history";
  import { loadSourcePage } from "$features/source";
  const loadDocumentPage = () => import("$features/local-file");
  import { bookmarkReveal } from "$features/bookmarks";
  import { loadTasksPage } from "$features/tasks";
  import { loadFocusCover, loadTimePage } from "$features/time";
  import { focus } from "$domain/time";
  import { loadAddressSuggestions, loadNewTabSearch } from "$features/search";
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
    PuzzleIcon,
    Download04Icon,
    ArrowLeft01Icon,
    ArrowRight01Icon,
  } from "@hugeicons/core-free-icons";
  import Key01Icon from "@hugeicons/core-free-icons/Key01Icon";
  import { isCompact, isHidden, toggleMode } from "$session/sidebar-mode.svelte";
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
    handleNativeSection("settings.section.newtab");
    void browserPage.open("settings");
  }
  // The account's dot and menu row come after the first frames: they are no
  // part of starting up.
  let AccountDot = $state.raw<Component | null>(null);
  let AccountMenu = $state.raw<Component<{ onopen: (event: MouseEvent) => void }> | null>(null);
  onMount(() => {
    void Promise.all([loadAccountDot(), loadAccountMenu()]).then(([dot, menu]) => {
      AccountDot = dot.default;
      AccountMenu = menu.default;
    });
  });
  function openAccount() {
    handleNativeSection("settings.section.account");
    void browserPage.open("settings");
  }
  function openPasswords() {
    handleNativeSection("settings.section.passwords");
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
  // A tab of another window carried over this one marks its place in the list.
  onMount(() => {
    const carried = (event: Event) => {
      const { detail } = event as CustomEvent<{ x: number; y: number; drag: number } | null>;
      void import("$session/tab-away").then(({ hovered }) => hovered(detail));
    };
    window.addEventListener("zephium:tab-drag", carried);
    return () => window.removeEventListener("zephium:tab-drag", carried);
  });
  // The room around the tabs, in the sidebar or the top band, has a menu of
  // its own where the engine would offer Reload.
  onMount(() =>
    installChromeMenu((event) => {
      if (!(event.target instanceof Element)) return;
      // A tab's cross and its badges are the tab's, not empty room.
      if (event.target.closest("[data-zephium-tab-id]")) return;
      if (event.target.closest(".browser-sidebar, .top-chrome"))
        tabs.openChromeMenu(event.clientX, event.clientY);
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
  // Settings stands beside the rail; a tool floats over the page instead.
  let paneled = $derived(browserPage.currentPage() === "settings");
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

  // Kept once it is there, for the same reason.
  let oldLogins = $state.raw<{
    profile: { id: string; name: string };
    Question: Awaited<ReturnType<typeof loadOldPasswordsQuestion>>["default"];
  } | null>(null);
  const ordinaryProfile = $derived(incognito ? undefined : tabs.profile()?.id);
  $effect(() => {
    const id = ordinaryProfile;
    // Asked about the profile on screen only. Another one is asked in its turn.
    if (untrack(() => oldLogins)?.profile.id !== id) oldLogins = null;
    if (!id) return;
    void oldPasswords(id).then(async (known) => {
      if (known !== "ask") return;
      const { default: Question } = await loadOldPasswordsQuestion();
      const now = tabs.profile();
      if (now?.id === id) oldLogins = { profile: { id, name: now.name }, Question };
    });
  });

  let tabNameTarget = $state<string | null>(null);
  let TabNameDialog = $state.raw<Component<{ id: string | null; ondismiss: () => void }> | null>(
    null,
  );
  let loadingTabName = false;
  function openTabName(id: string) {
    const tab = tabs.tabs().find((tab) => tab.id === id);
    if (!tab?.url || (tab.content ?? "web") !== "web") return false;
    tabNameTarget = id;
    if (!TabNameDialog && !loadingTabName) {
      loadingTabName = true;
      void import("./TabNameDialog.svelte")
        .then((module) => (TabNameDialog = module.default))
        .catch(() => {
          tabNameTarget = null;
          notices.show(m.surface_render_failed());
        })
        .finally(() => (loadingTabName = false));
    }
    return true;
  }

  let handledCommand = 0;
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === 0 || command.seq === handledCommand) return;
    handledCommand = command.seq;
    untrack(() => {
      if (command.id === "split.choose") chooseSplit();
      if (command.id === "tab.copyLink") void tabs.copyMenuTargetLink().then(linkCopied);
      if (command.id === "tab.selection.copyLinks")
        void tabs.copyMenuSelectionLinks().then(linkCopied);
      if (command.id === "page.copyLink") void tabs.copyActiveLink().then(linkCopied);
      if (command.id.startsWith("page.copyLink:"))
        void tabs.copyPageLink(command.id.slice("page.copyLink:".length)).then(linkCopied);
      if (command.id === "empty.newFolder") tabs.draftFolderOfActive();
      if (command.id.startsWith("tabs.layout."))
        void preferences.set("ui.tab-layout", command.id.slice("tabs.layout.".length));
      if (command.id.startsWith("tab.name.rename:")) {
        openTabName(command.id.slice("tab.name.rename:".length));
      }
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
  // The person's Studio colour is worn on the new tab alone, as one ground
  // through the whole window. A split keeps it inside its own half, and a
  // chosen picture has a ground of its own.
  const studio = $derived(folio.current(preferences.value("ui.folio-colors")));
  const newTabAlone = $derived(
    newTabShown && !tabs.splitGroup()?.members.includes(tabs.activeId() ?? "") && !newTabImage(),
  );
  const canvas = $derived(newTabAlone && studio.colors.length > 0 && studio.strength > 0);
  // Beside a column of tabs the new tab's group stands at the window's centre,
  // not the page's. A half of a split keeps it in its half.
  const newTabByWindow = $derived(
    !tabLayout.isHorizontal() && !tabs.splitGroup()?.members.includes(tabs.activeId() ?? ""),
  );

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
  const updateNotice = $derived(updateNotices.current());
  let release = $state.raw<ReleaseView | null>(null);
  let Release = $state.raw<Awaited<ReturnType<typeof loadRelease>>>();
  onMount(() => {
    const changed = (event: Event) => {
      const { detail } = event as CustomEvent<ReleaseView | null>;
      release = detail && detail.phase !== "idle" && detail.phase !== "checking" ? detail : null;
      if (release && !Release)
        void loadRelease().then(
          (view) => (Release = view),
          () => {},
        );
    };
    window.addEventListener("rich:release", changed);
    return () => window.removeEventListener("rich:release", changed);
  });
  const profileWarning = $derived(
    !incognito &&
      horizontal &&
      !updateNotice.pill &&
      (updateNotice.card?.kind === "security" || updateNotice.card?.kind === "cleanup"),
  );
  // Saved passwords belong to the ordinary page in front, and to nothing else.
  const passwordTab = $derived(
    incognito || inWork || browserPage.currentPage() !== null ? null : tabs.activeId(),
  );
  const passwordCard = $derived(pagePasswords.card(passwordTab));
  const passwordField = $derived(pagePasswords.field(passwordTab));
  $effect(() => {
    const tab = passwordTab;
    if (tab) return () => pagePasswords.leaveField(tab);
  });
  const downloadProfile = $derived(incognito ? undefined : tabs.profile()?.id);
  const transfers = $derived(downloadProfile ? new DownloadSession(downloadProfile) : null);
  $effect(() => {
    const current = transfers;
    if (!current) return;
    untrack(() => void current.start(false));
    return () => current.stop();
  });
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

  // Tools are no longer the sidebar's card or column panel: each hangs as
  // its own floating panel from the top-right, anchored to the button that
  // asked for it (the approved place()), over the page through the native
  // overlay cut. In Work the canvas keeps its own tool pane, so the floating
  // host stands down there.
  const toolPanelOwner = {};
  let panelEl = $state<HTMLElement>();
  let panelLeaving = $state(false);
  let panelPos = $state({ right: 9, top: 89 });
  let floating = $derived(toolHost.activePanel() !== null && !inWork);
  const panelLabels: Record<string, () => string> = {
    notes: m.tool_notes,
    tasks: m.tool_tasks,
    time: m.tool_time,
    history: m.browser_history_title,
    downloads: m.browser_downloads_title,
    bookmarks: m.tool_bookmarks,
    openTabs: m.open_tabs,
    extensions: m.section_extensions,
    appearance: m.section_appearance,
    performance: m.section_performance,
  };
  let panelLabel = $derived(panelLabels[toolHost.activePanel() ?? ""]?.() ?? "");
  /** A toolbar button the person has not switched off in Settings. */
  const toolbarButton = (name: "passwords" | "extensions" | "bookmarks" | "downloads" | "tabs") =>
    preferences.value(`ui.button-${name}`) !== "false";

  function closePanel(restore = false) {
    if (!floating || panelLeaving) return;
    const anchor = toolHost.panelAnchor();
    const finish = () => {
      panelLeaving = false;
      toolHost.close();
      if (restore && anchor?.isConnected) anchor.focus({ preventScroll: true });
    };
    if (
      window.matchMedia("(prefers-reduced-motion: reduce)").matches ||
      document.documentElement.dataset.reduceMotion === "true"
    ) {
      finish();
      return;
    }
    panelLeaving = true;
    leaveTimer = setTimeout(finish, 105);
  }
  let leaveTimer: ReturnType<typeof setTimeout> | undefined;

  // A control's second press puts its panel away as any other close does, and
  // a press during that motion brings it back; a late finish never takes the
  // panel asked for since.
  function togglePanel(kind: toolHost.PanelKind, anchor: HTMLElement) {
    const shown = floating && toolHost.activePanel() === kind;
    if (shown && !panelLeaving) return closePanel();
    clearTimeout(leaveTimer);
    panelLeaving = false;
    if (!shown) toolHost.open(kind, anchor);
  }

  $effect(() => {
    const kind = toolHost.activePanel();
    const element = panelEl;
    if (!kind || !element || inWork) return;
    let live = true;
    const place = () => {
      const top = band ? Math.round(band.getBoundingClientRect().bottom) + 3 : 89;
      const anchor =
        toolHost.panelAnchor()?.isConnected === true
          ? toolHost.panelAnchor()
          : document.querySelector<HTMLElement>(".shelf .case");
      const width = element.offsetWidth || 364;
      // The drawer stands at the window's edge; a short panel hangs under its
      // button, kept inside the window.
      let right = 9;
      if (anchor && kind !== "bookmarks") {
        const box = anchor.getBoundingClientRect();
        right = Math.max(9, Math.min(window.innerWidth - box.right, window.innerWidth - width - 9));
      }
      panelPos = { right: Math.round(right), top };
    };
    void tick().then(() => {
      if (!live) return;
      place();
      tabLayout.showPanel(toolPanelOwner, element);
    });
    const settle = setTimeout(place, 60);
    window.addEventListener("resize", place);
    return () => {
      live = false;
      clearTimeout(settle);
      window.removeEventListener("resize", place);
      tabLayout.hidePanel(toolPanelOwner);
    };
  });

  // A press outside the panel and outside the controls that ask for it puts
  // it away. A press on the page itself lands in the native view and never
  // reaches this document; it takes focus with it instead, as Disclosure
  // already treats a window blur.
  $effect(() => {
    if (!floating) return;
    const outside = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (panelEl?.contains(target)) return;
      if (target instanceof Element && target.closest("[data-top-chrome]")) return;
      if (target instanceof Element && target.closest(".shelf .case")) return;
      if (target instanceof Element && target.closest("[data-panel-anchor]")) return;
      // Menu popups are portalled to the body (Select, Menu): a choice there
      // belongs to the control that opened it, not away from the panel.
      if (target instanceof Element && target.closest(".ui-menu")) return;
      closePanel();
    };
    const away = () => closePanel();
    window.addEventListener("pointerdown", outside, true);
    window.addEventListener("blur", away);
    return () => {
      window.removeEventListener("pointerdown", outside, true);
      window.removeEventListener("blur", away);
    };
  });

  // Escape puts the panel away: first out of a field being typed in, and
  // never over a menu opened inside the panel, which takes the key itself.
  function escapePanel(event: KeyboardEvent) {
    if (
      event.key === "Escape" &&
      event.target instanceof Element &&
      event.target.closest("[data-folio-picker]")
    )
      return;
    if (
      !floating ||
      panelLeaving ||
      event.key !== "Escape" ||
      event.defaultPrevented ||
      event.isComposing ||
      event.keyCode === 229
    )
      return;
    if (
      document.querySelector(".ui-disclosure-panel[data-open='true'], .ui-menu[data-state='open']")
    )
      return;
    const active = document.activeElement;
    if (
      active instanceof HTMLElement &&
      panelEl?.contains(active) &&
      (active.isContentEditable ||
        active instanceof HTMLInputElement ||
        active instanceof HTMLTextAreaElement)
    ) {
      event.preventDefault();
      active.blur();
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    closePanel(true);
  }

  // Tab stays inside the open panel, wrapping at both ends.
  function trapTab(event: KeyboardEvent) {
    if (event.key !== "Tab" || !panelEl) return;
    const focusable = [
      ...panelEl.querySelectorAll<HTMLElement>(
        'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), a[href], [tabindex]:not([tabindex="-1"])',
      ),
    ].filter((entry) => entry.getClientRects().length > 0 && !entry.closest("[inert]"));
    if (!focusable.length) return;
    const first = focusable[0]!;
    const last = focusable.at(-1)!;
    const active = document.activeElement;
    if (!panelEl.contains(active)) {
      event.preventDefault();
      (event.shiftKey ? last : first).focus({ preventScroll: true });
    } else if (!event.shiftKey && active === last) {
      event.preventDefault();
      first.focus({ preventScroll: true });
    } else if (event.shiftKey && active === first) {
      event.preventDefault();
      last.focus({ preventScroll: true });
    }
  }
</script>

<svelte:window
  onkeydowncapture={(event) => {
    if (
      event.key === "F2" &&
      !event.defaultPrevented &&
      !event.isComposing &&
      event.target instanceof Element
    ) {
      const row = event.target
        .closest("button.tab-open, button.rail-item")
        ?.closest<HTMLElement>("[data-zephium-tab-id]");
      if (row?.dataset.zephiumTabId && openTabName(row.dataset.zephiumTabId)) {
        event.preventDefault();
        event.stopPropagation();
        return;
      }
    }
    const wasSplit = splitting || pendingSplit !== null;
    escapeSplit(event);
    if (!wasSplit) escapePanel(event);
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

{#snippet passwordVault(profile: string)}
  {#await import("$features/passwords") then loaded}
    <loaded.NativeVault {profile} />
  {:catch}
    <p role="alert">{m.vault_unavailable()}</p>
  {/await}
{/snippet}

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
{#snippet warningRow()}
  {#if Release && release?.later}<Release view={release} menu />{/if}
  {#if profileWarning}<UpdateNotice view="menu" onabout={openAbout} />{/if}
{/snippet}
{#snippet accountRow(close: (event: MouseEvent) => void)}
  {#if AccountMenu}<AccountMenu
      onopen={(event) => {
        close(event);
        openAccount();
      }}
    />{/if}
{/snippet}
{#snippet accountMark()}{#if AccountDot}<AccountDot />{/if}{/snippet}
{#snippet endControls()}
  {#if toolbarButton("tabs")}<button
      class="band-action"
      type="button"
      data-panel-anchor
      aria-label={m.open_tabs()}
      onclick={(event) => {
        // Work keeps its canvas tools; the strip's list button there still
        // reaches the native tab switcher.
        if (inWork) openSwitcher();
        else togglePanel("openTabs", event.currentTarget);
      }}><Icon icon={ListViewIcon} size={16} /></button
    >{/if}
  {#if !incognito}<ToolShelf
      compact
      roomy
      menu
      warning={profileWarning || release?.later ? warningRow : undefined}
      account={accountRow}
      mark={accountMark}
      ontabs={(anchor) => toolHost.open("openTabs", anchor)}
      onpasswords={openPasswords}
      onPanelOpen={(panel) => {
        // One floating surface at a time: the profile stack takes the
        // top-right corner from any tool panel still hanging there.
        toolHost.close();
        tabLayout.showPanel(shelfPanel, panel);
      }}
      onPanelClose={() => tabLayout.hidePanel(shelfPanel)}
    />{/if}
{/snippet}
<div
  class="shell flex h-screen w-screen flex-col p-2"
  data-tauri-drag-region
  class:pb-0={inWork}
  data-caption
  data-canvas={canvas || undefined}
  data-plain-newtab={(newTabAlone && !canvas) || undefined}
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
    <!-- The row the window's own buttons stand in is marked: native centres
         them on it. -->
    <div
      class="address-row"
      class:vertical={!horizontal}
      data-caption-row={!horizontal || undefined}
      data-tauri-drag-region
    >
      {#if !horizontal}{@render layoutControls()}{/if}
      <NavControls />
      <div class="address-grow">
        <AddressField
          compact={false}
          sidebarVisible={true}
          bottomGap={false}
          loadSuggestions={loadAddressSuggestions}
          onsuggest={() => closePanel()}
        >
          {#snippet trailing(page)}
            <UtilityTray
              label={page === null
                ? m.utilities()
                : page.warning
                  ? m.site_info_label_status({ status: page.warning })
                  : m.site_info_label()}
              warning={page?.warning}
              onopen={(panel) => {
                toolHost.close();
                tabLayout.showPanel(utilityPanel, panel);
              }}
              onclose={() => tabLayout.hidePanel(utilityPanel)}
            >
              {#snippet children(open)}
                {#snippet siteHead(name: string | null, control?: Snippet)}
                  <SiteHead {page} label={name}>{@render control?.()}</SiteHead>
                {/snippet}
                <BlockerShield {open} head={page ? siteHead : undefined} />
                <SiteDetails {page} {open} />
              {/snippet}
            </UtilityTray>
          {/snippet}
        </AddressField>
      </div>
      {#if !horizontal}<div
          class="window-grip"
          data-tauri-drag-region
          aria-hidden="true"
        ></div>{/if}
      {#if !incognito}<PinnedExtensions />
        <div class="band-actions" data-extension-anchor>
          {#if toolbarButton("passwords") && passwordTab && pagePasswords.ready(passwordTab)}<button
              type="button"
              class="band-action"
              aria-label={m.page_password_fill()}
              aria-haspopup="dialog"
              aria-expanded={passwordCard === "fill"}
              onclick={() => {
                toolHost.close();
                pagePasswords.toggle(passwordTab);
              }}><Icon icon={Key01Icon} size={16} /></button
            >{/if}
          {#if toolbarButton("extensions") && webext.isAvailable()}<button
              type="button"
              class="band-action"
              data-panel-anchor
              data-extensions-button
              aria-label={m.section_extensions()}
              aria-haspopup="dialog"
              aria-expanded={toolHost.activePanel() === "extensions"}
              onclick={(event) => togglePanel("extensions", event.currentTarget)}
              ><Icon icon={PuzzleIcon} size={16} /></button
            >{/if}
          {#if toolbarButton("bookmarks")}<button
              type="button"
              class="band-action"
              data-panel-anchor
              aria-label={m.tool_bookmarks()}
              onclick={(event) => togglePanel("bookmarks", event.currentTarget)}
              ><Icon icon={Bookmark02Icon} size={16} /></button
            >{/if}
          {#if toolbarButton("downloads")}<button
              type="button"
              class="band-action"
              data-panel-anchor
              aria-label={m.menu_downloads()}
              onclick={(event) => togglePanel("downloads", event.currentTarget)}
              ><Icon icon={Download04Icon} size={16} />{#if transfers}{#key transfers}<DownloadPulse
                    session={transfers}
                  />{/key}{/if}</button
            >{/if}
        </div>{/if}
      {#if !horizontal}{@render endControls()}{/if}
      {#if horizontal && splitting}<div class="flex shrink-0 items-center gap-1">
          <p class="text-[12px] text-accent-text" aria-live="polite">{m.choose_split()}</p>
          <Button variant="ghost" bind:ref={splitCancel} onclick={() => finishSplit()}
            >{m.action_cancel()}</Button
          >
        </div>{/if}

      {#if horizontal}{#if !profileWarning}<UpdateNotice
            view="glyph"
            onabout={openAbout}
          />{/if}<PrivateReturn compact />{/if}
    </div>
    {#if passwordTab && passwordCard}{#await loadPagePasswords() then { default: Card }}{#key `${passwordTab}:${passwordCard}`}<div
            class="password-card"
          >
            <Card
              tab={passwordTab}
              kind={passwordCard}
              profile={tabs.profile()?.name ?? ""}
              onclose={() => pagePasswords.close(passwordTab)}
              onmanage={() => {
                pagePasswords.close(passwordTab);
                openPasswords();
              }}
            />
          </div>{/key}{/await}{/if}
  </div>
  <div class="body-row top-body">
    <Sidebar bandNavigation topBar={horizontal} cardOut={false}
      >{#snippet browserBody(compact)}
        {#if horizontal}{@render topCardBody()}
        {:else}
          <!-- One column in both environments: only what it lists changes, and the
           new list settles in where the old one was. -->
          {#key inWork}<div class="sidebar-mode-body" data-arriving={modeSwitched}>
              {#if compact}
                <TabRail
                  entries={besideRail && !inWork ? railCurrent : railTabs}
                  treeEntries={!inWork && !besideRail ? [...tree.pinned, ...tree.today] : undefined}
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
                    <p class="flex-1 text-[12px] text-accent-text" aria-live="polite">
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
                />
                <!-- Brief notices and downloads sit at the foot of the column, by the dock. -->
                <SidebarNotice />
                {#if transfers}<DownloadStatus
                    shared={transfers}
                    profile={tabs.profile()!.id}
                    onopen={() => toolHost.open("downloads")}
                  />{/if}
                <UpdateNotice view="cards" />
                <PrivateReturn />
                {@render player(false)}
              {/if}
            </div>{/key}{/if}
      {/snippet}{#snippet dock(compact)}{#if horizontal}<PrivateReturn
            compact
          />{:else if compact && incognito}{@render player(true)}<PrivateBar
            compact
          />{:else if compact}{@render player(true)}<PrivateReturn compact /><UpdateNotice
            view="glyph"
            onabout={openAbout}
          /><Dock compact tools={false}>
            {#snippet sites()}<EssentialsRail
                entries={railEssentials}
                onSelect={selectTab}
              />{/snippet}
          </Dock>{:else if incognito}
          <!-- A private window keeps nothing, so it has no tools or kept sites;
             its foot names the scope and closes it. -->
          <PrivateBar />{:else}<Dock tools={false}>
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
          </Dock>{/if}{/snippet}{#snippet settingsNavigation()}{@render settingsStageNav()}{/snippet}</Sidebar
    >
    <div class="stage-column">
      {#if browserPage.navigationFailed()}<div class="navigation-error" role="alert">
          {m.browser_nav_failed()}
        </div>{/if}
      <!-- Where the column has no room for them, notices come to the stage. -->
      {#if horizontal || (isCompact() && !inWork)}<div class="stage-notices">
          <SidebarNotice /><HidingBar />
        </div>{/if}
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
                  {canvas}
                  byWindow={newTabByWindow}
                  oncustomize={openSettings}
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
                        >{#snippet children(View)}<View vault={passwordVault} />{/snippet}</LazyView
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
                {:else if browserPage.currentPage() === "local_file"}
                  {#key tabs.activeId()}<LazyView
                      loader={loadDocumentPage}
                      loadingLabel={m.surface_loading()}
                      failureLabel={m.surface_render_failed()}
                      retryLabel={m.surface_retry()}
                      >{#snippet children(View)}<View
                          tab={tabs.activeId() ?? ""}
                        />{/snippet}</LazyView
                    >{/key}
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
{#if passwordTab && passwordField}{#await loadFieldPasswords() then { default: Field }}{#key passwordField.id}<Field
        tab={passwordTab}
        field={passwordField}
        onclose={() => pagePasswords.leaveField(passwordTab)}
        onmanage={() => {
          pagePasswords.leaveField(passwordTab);
          openPasswords();
        }}
      />{/key}{/await}{/if}
{#if floating}{#key toolHost.activePanel()}<div
      bind:this={panelEl}
      class="folio-panel"
      data-surface
      class:leaving={panelLeaving}
      inert={panelLeaving}
      role="dialog"
      tabindex="-1"
      aria-label={panelLabel}
      data-panel={toolHost.activePanel()}
      style:right={`${panelPos.right}px`}
      style:top={`${panelPos.top}px`}
      style:--panel-top={`${panelPos.top}px`}
      onkeydown={trapTab}
    >
      {#if toolHost.activeTool()}<LazyView
          loader={loadToolSlot}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View
              tool={toolHost.activeTool()!}
              profile={tabs.profile()?.id ?? "unbound"}
              onclose={() => closePanel(true)}
            />{/snippet}</LazyView
        >
      {:else if toolHost.activePanel() === "appearance"}<LazyView
          loader={loadAppearance}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View onclose={() => closePanel(true)} />{/snippet}</LazyView
        >
      {:else if toolHost.activePanel() === "openTabs"}<LazyView
          loader={loadOpenTabsPanel}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View
              onclose={() => closePanel(true)}
              onactivate={(id) => selectTopTab(id)}
            />{/snippet}</LazyView
        >
      {:else if toolHost.activePanel() === "extensions"}<LazyView
          loader={loadExtensionsPanel}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View
              onclose={() => closePanel(true)}
              onchoose={() => closePanel()}
            />{/snippet}</LazyView
        >
      {:else if toolHost.activePanel() === "performance"}<LazyView
          loader={loadPerformancePanel}
          loadingLabel={m.surface_loading()}
          failureLabel={m.surface_render_failed()}
          retryLabel={m.surface_retry()}
          >{#snippet children(View)}<View onclose={() => closePanel(true)} />{/snippet}</LazyView
        >
      {/if}
    </div>{/key}{/if}
{#if ClearSiteData}<ClearSiteData />{/if}
{#if Release && release && !release.later && !incognito && !oldLogins && !passwordCard && !passwordField}
  <Release view={release} />
{/if}
{#if oldLogins}{@const { profile, Question } = oldLogins}{#key profile.id}<Question
      profile={profile.id}
      name={profile.name}
    />{/key}{/if}
{#if TabNameDialog}<TabNameDialog
    id={tabNameTarget}
    ondismiss={() => (tabNameTarget = null)}
  />{/if}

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

  .shell[data-tab-layout="sidebar"] {
    padding-inline-start: var(--g);
    padding-top: var(--g);

    --sidebar-row-gap: var(--g);
  }

  /* The top band starts 4px from the window's top edge, not at the shell's
     full padding: the strip's own 2px and the header's 4px are one measure. */
  .shell[data-tab-layout="sidebar"]:not(.pb-0) {
    padding-bottom: var(--g);
  }

  /* Behind the band, the column and the new tab alike, so no seam divides
     them; it fades as a page takes the new tab's place. */
  .shell {
    isolation: isolate;
  }

  .shell::before {
    content: "";
    position: fixed;
    inset: 0;
    z-index: -1;
    pointer-events: none;
    background: var(--folio-wash, none);
    opacity: 0;
    transition: opacity calc(var(--motion-slow) + 40ms) var(--ease-out);
  }

  .shell[data-canvas]::before {
    opacity: calc(var(--folio-amount, 0) * 0.85);
  }

  /* Without the colour the window still takes one ground beside a new tab:
     a page sheet against the chrome, or against the window's material, shows
     its edge as a seam. The chrome's colour keeps the current tab raised. */
  .shell[data-plain-newtab]::before {
    background: var(--color-chrome);
    opacity: 1;
  }

  .shell[data-plain-newtab] :global(.newtab) {
    background: var(--color-chrome);
  }

  /* Over the colour, the chrome's quiet words and marks come closer to the
     text so they stay readable at the strongest setting. */
  .shell[data-canvas] :global(:is(.top-chrome, .browser-sidebar)) {
    --canvas-quiet: color-mix(in srgb, var(--color-text) 86%, transparent);
    --color-muted: var(--canvas-quiet);
    --color-faint: var(--canvas-quiet);
    --color-label-secondary: var(--color-text);
  }

  /* The playing speaker takes more of the ink over the colour, and muted
     never stands out over it. */
  .shell[data-canvas] :global(.audio-speaker) {
    --speaker-accent: 50%;
  }

  .shell[data-canvas] :global(.audio-speaker[data-muted]) {
    --canvas-quiet: color-mix(in srgb, var(--color-text) 68%, transparent);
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

    /* The band is an isolated context, which
       would trap every dropdown inside it — profile menu, site tray, page
       requests — under later siblings such as the New Tab page, whose own
       context then takes the clicks. Lifting the whole band above the stage
       (still below the floating tool panels at 40) keeps its menus on top. */
    isolation: isolate;
    position: relative;
    z-index: 35;
  }

  .address-row {
    display: flex;
    align-items: center;
    height: calc(var(--u) + 2px);
    gap: 4px;
    min-width: 0;
    padding-inline: 0;
  }

  /* Hangs from the band like the tool panels, at the window's end. */
  .password-card {
    position: absolute;
    inset-block-start: calc(100% + 3px);
    inset-inline-end: 9px;
    inline-size: min(364px, calc(100vw - 18px));
    z-index: 1;
  }

  /* 64px of drag room, down to 24px only when the row cannot hold it. */
  .window-grip {
    flex: 0 100 64px;
    min-width: 24px;
    align-self: stretch;
  }

  .band-actions {
    display: flex;
    flex: none;
    gap: 4px;
  }

  /* Alone at the end of the address row, under the tabs, they keep clear of
     the address. Beside the window's buttons the grip does that. */
  .address-row:not(.vertical) .band-actions {
    min-width: calc(3 * var(--u));
    justify-content: flex-end;
  }

  .band-action {
    position: relative;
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

  .shell[data-caption] .vertical {
    padding-inline: 4px var(--caption-room);
  }

  /* The width the address keeps before pinned extensions give their room. */
  .address-grow {
    margin-inline: 6px;
    flex: 1 1 280px;
    min-width: 0;
  }

  :global(:root[data-address="float"]) .address-grow {
    max-width: min(720px, 60vw);
    margin-inline: auto;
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
    width: min(94%, clamp(935px, 68cqw, 1280px));
    height: min(calc(100% - 28px), clamp(595px, 75cqh, 850px));
    position: absolute;
    inset: 0;
    margin: auto;
    overflow: hidden;
    border-radius: var(--radius-portal);
    background: var(--color-surface);
    box-shadow: var(--shadow-overlay);
    min-height: 0;
  }

  .stage-page:has(> .settings-stage) {
    position: relative;
    isolation: isolate;
    container-type: size;
    background: var(--color-page);
  }

  @container (max-width:930px) {
    .settings-stage {
      width: 96%;
    }

    .settings-stage .settings-stage-nav {
      width: 202px;
    }
  }

  .settings-stage-nav {
    display: flex;
    flex: none;
    flex-direction: column;
    width: 235px;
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

  /* The floating tool panel: the approved aside, hung from the band's
     bottom edge at the invoker's place, over the page, never in its flow. */
  .folio-panel[data-panel="appearance"] {
    width: min(390px, calc(100vw - 18px));
  }

  .folio-panel {
    position: fixed;
    z-index: 40;
    display: flex;
    flex-direction: column;
    width: min(364px, calc(100vw - 18px));
    max-block-size: calc(100dvh - var(--panel-top, 89px) - 12px);
    overflow-y: auto;
    scrollbar-width: thin;
    padding: calc(4px + var(--g));
    border-radius: var(--radius-aside);
    background: var(--color-menu);
    backdrop-filter: blur(26px) saturate(127%);
    box-shadow: var(--shadow-float);
    animation: folio-panel-in 160ms ease-out backwards;
  }

  .folio-panel.leaving {
    animation: folio-panel-out 105ms ease-out forwards;
  }

  /* Bookmarks stand as a drawer: the window's height, in from its side. */
  .folio-panel[data-panel="bookmarks"] {
    block-size: calc(100dvh - var(--panel-top, 89px) - 12px);
    animation: folio-drawer-in var(--motion-base) var(--ease-emphasized) backwards;
  }

  .folio-panel[data-panel="bookmarks"].leaving {
    animation: folio-drawer-out var(--motion-fast) var(--ease-smooth) forwards;
  }

  @keyframes folio-drawer-in {
    from {
      translate: 24px 0;
    }
  }

  @keyframes folio-drawer-out {
    to {
      opacity: 0;
      translate: 16px 0;
    }
  }

  .folio-panel > :global(*) {
    flex: none;
  }

  .folio-panel > :global(.folio-results) {
    flex: 0 1 auto;
    min-height: 0;
  }

  /* The entrances only move: the page is cut away under a panel, so one that
     faded in would show an empty box there first. */
  @keyframes folio-panel-in {
    from {
      translate: 0 -6px;
    }
  }

  @keyframes folio-panel-out {
    to {
      opacity: 0;
      translate: 0 -5px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .folio-panel,
    .folio-panel[data-panel="bookmarks"],
    .folio-panel[data-panel="bookmarks"].leaving {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .folio-panel,
  :global(:root[data-reduce-motion="true"]) .folio-panel[data-panel="bookmarks"],
  :global(:root[data-reduce-motion="true"]) .folio-panel[data-panel="bookmarks"].leaving {
    animation: none;
  }

  /* A panel shows itself once, at its own size: with its view or its first
     read still on the way it would grow under the eye. One that never
     arrives shows what it has after a moment. */
  .folio-panel:not(.leaving):has(
      :global(:is(.load-state[role="status"], .tool-load-state, [data-settling]))
    ) {
    opacity: 0;
    animation: folio-panel-wait 0s 1.5s forwards;
  }

  @keyframes folio-panel-wait {
    to {
      opacity: 1;
    }
  }
</style>
