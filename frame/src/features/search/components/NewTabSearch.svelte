<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { reducedMotion } from "$shared/lib/motion";
  import {
    ArrowDown01Icon,
    ArrowRight01Icon,
    Cancel01Icon,
    FlashIcon,
    Globe02Icon,
    HistoryIcon,
    Settings02Icon,
    SidebarLeftIcon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import SearchField from "$shared/ui/SearchField";
  import IconButton from "$shared/ui/IconButton";
  import Icon from "$shared/ui/Icon";
  import type { MenuEntry } from "$shared/ui/Menu";
  import ResultList from "./ResultList.svelte";
  import { createSearchSurface, type SearchScope } from "../lib/search-surface.svelte";
  import { parkCaret } from "$shared/lib/parked-caret";
  import { preferences } from "$domain/preferences";
  import { favicons } from "$domain/favicons";
  import { engineMarkUrl } from "$shared/ui/EngineMark";
  import { shortcutFor, shortcutKeyword, withShortcut } from "$shared/lib/search-shortcuts";

  let {
    tabId,
    loadMenu,
    onsettings,
    onactive,
  }: {
    onsettings?: () => void;
    tabId: string | null;
    loadMenu?: () => Promise<typeof import("$shared/ui/Menu")>;
    /** Whether a query is in the field, so the page can make room for it. */
    onactive?: (active: boolean) => void;
  } = $props();

  // The portal's area: web by default, narrowed to open tabs or to history
  // from the scope button. The engine choice stays its own control beside it.
  let scope = $state<SearchScope>("web");
  const scopeLabels: Record<SearchScope, () => string> = {
    web: m.panel_search_mode,
    tabs: m.search_tabs,
    history: m.search_history,
  };

  // The search session is bound to one blank tab for the life of this
  // component; Shell keys the surface on the active tab, so a change is a
  // remount, never a reassignment underneath a live session.
  const surface = createSearchSurface({
    tabId: untrack(() => tabId),
    destinations: [],
    onTool: () => {},
    scope: () => scope,
  });

  // The scope menu loads lazily like the engine menu beside it.
  let MenuView = $state<(typeof import("$shared/ui/Menu"))["default"] | null>(null);
  let scopeOpen = $state(false);
  let scopeLoading: Promise<void> | null = null;
  function loadScopeMenu(opening = false) {
    if (!loadMenu) return;
    scopeLoading ??= loadMenu()
      .then((module) => {
        MenuView = module.default;
      })
      .catch(() => {
        scopeLoading = null;
      });
    if (opening) void scopeLoading.then(() => (scopeOpen = true));
  }
  // One dropdown under the R: the portal's area first, then the engine a web
  // query goes to (and the site shortcuts beside it). The approved portal
  // carries no second mark beside the R; the choice stays reachable here.
  const ENGINES = ["google", "duckduckgo", "bing", "brave"];
  let shortcuts = $derived(preferences.searchShortcuts());
  let engine = $derived(preferences.value("search.engine"));
  let named = $derived(shortcutFor(surface.query, shortcuts));
  const markOf = (home: string) => favicons.forPage(home);
  const scopeEntries = $derived<MenuEntry[]>([
    {
      kind: "item",
      id: "scope:web",
      label: scopeLabels.web(),
      icon: Globe02Icon,
      checked: scope === "web",
    },
    {
      kind: "item",
      id: "scope:tabs",
      label: scopeLabels.tabs(),
      icon: SidebarLeftIcon,
      checked: scope === "tabs",
    },
    {
      kind: "item",
      id: "scope:history",
      label: scopeLabels.history(),
      icon: HistoryIcon,
      checked: scope === "history",
    },
    { kind: "separator" },
    { kind: "heading", label: m.search_menu_engines() },
    ...shortcuts
      .filter((entry) => ENGINES.includes(entry.id))
      .map((entry): MenuEntry => ({
        kind: "item",
        id: `engine:${entry.id}`,
        label: entry.name,
        icon: Globe02Icon,
        image: engineMarkUrl(entry.id),
        checked: entry.id === engine,
      })),
    ...(shortcuts.some((entry) => entry.enabled && !ENGINES.includes(entry.id))
      ? [
          {
            kind: "submenu" as const,
            label: m.search_menu_shortcuts(),
            icon: FlashIcon,
            entries: shortcuts
              .filter((entry) => entry.enabled && !ENGINES.includes(entry.id))
              .map((entry): MenuEntry => ({
                kind: "item",
                id: `shortcut:${entry.id}`,
                label: entry.name,
                icon: Globe02Icon,
                image: engineMarkUrl(entry.id),
                site: {
                  image: markOf(entry.home_url)?.image ?? null,
                  tone: markOf(entry.home_url)?.tone,
                },
                hint: shortcutKeyword(entry),
              })),
          },
        ]
      : []),
    ...(onsettings
      ? [
          {
            kind: "item" as const,
            id: "settings",
            label: m.search_menu_edit(),
            icon: Settings02Icon,
          },
        ]
      : []),
  ]);
  function pickScope(id: string) {
    scope = id as SearchScope;
    input?.focus();
  }
  function pickMenu(id: string) {
    if (id.startsWith("scope:")) {
      pickScope(id.slice("scope:".length));
      return;
    }
    if (id === "settings") {
      onsettings?.();
      return;
    }
    const [kind, value] = id.split(/:(.*)/su) as [string, string];
    if (kind === "engine") {
      void preferences.set("search.engine", value);
      picked(
        named && ENGINES.includes(named.id)
          ? withShortcut(surface.query, "", shortcuts).trim()
          : null,
      );
      return;
    }
    const entry = shortcuts.find((item) => item.id === value);
    if (entry) picked(withShortcut(surface.query, shortcutKeyword(entry), shortcuts));
  }

  let input = $state<HTMLInputElement>();
  let root: HTMLDivElement;
  let list = $state<HTMLElement>();
  let content = $state<HTMLElement>();
  let contentHeight = $state(0);
  /** Height is only animated once a first measurement exists, so the sheet
   *  does not grow out of nothing when it opens. */
  let measured = $state(false);
  // The sheet drops into whatever is below the field and never past it.
  let available = $state(420);

  let active = $derived(surface.query.trim().length > 0);

  function picked(next: string | null) {
    if (next !== null) surface.changed(next);
    const field = input;
    if (!field) return;
    field.focus();
    if (next !== null) {
      field.value = next;
      field.setSelectionRange(next.length, next.length);
    }
  }
  let visible = $derived(
    surface.open &&
      active &&
      (surface.rows.length > 0 || surface.empty || surface.failed || surface.error !== "none"),
  );

  $effect(() => {
    surface.setList(list);
  });
  $effect(() => {
    const report = onactive;
    const value = active;
    untrack(() => report?.(value));
  });
  $effect(() => () => untrack(() => onactive)?.(false));
  $effect(() => {
    // Reading the completion is what makes this run on each settled answer.
    void surface.query;
    surface.applyCompletion(input);
  });
  $effect(() => {
    const element = content;
    if (!element) {
      measured = false;
      return;
    }
    // Sizing the sheet to its content turns a result arriving into a single
    // settling movement rather than a jump.
    const observer = new ResizeObserver(([entry]) => {
      // Border box, because the padding is part of what the sheet must be
      // tall enough to show; a content-box measurement leaves a scrollbar.
      contentHeight = entry!.borderBoxSize[0]!.blockSize;
      requestAnimationFrame(() => (measured = true));
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  function measure() {
    available = Math.max(
      160,
      Math.min(520, window.innerHeight - root.getBoundingClientRect().bottom - 32),
    );
  }

  function keydown(event: KeyboardEvent) {
    // See LauncherPanel: WebKit's committing keydown arrives after compositionend.
    if (surface.composing || event.isComposing || event.keyCode === 229) return;
    if (event.key === "Backspace" && surface.backspace()) {
      event.preventDefault();
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      void surface.move(event.key === "ArrowDown" ? 1 : -1);
    } else if (event.key === "Escape") {
      if (surface.dismiss()) event.preventDefault();
    } else if (event.key === "Enter") {
      event.preventDefault();
      surface.submit();
    }
  }

  onMount(() => {
    input?.focus();
    measure();
    window.addEventListener("resize", measure);
    const stop = surface.mount();
    const unpark = input ? parkCaret(input, () => {}) : () => {};
    return () => {
      window.removeEventListener("resize", measure);
      unpark();
      stop();
    };
  });
</script>

{#snippet scopeTrigger()}
  {#if scope === "web"}<svg
      class="search-r"
      width="23"
      height="21"
      viewBox="0 0 124 108"
      fill="currentColor"
      aria-hidden="true"
      ><path
        d="M0 0H84C107 0 124 16 124 37C124 56 110 72 88 74L122 108H89L37 55V108H1L15 63Q18 50 32 50H86C103 50 104 24 86 24H22Z"
      /></svg
    >{:else if scope === "tabs"}<Icon icon={SidebarLeftIcon} size={20} />{:else}<Icon
      icon={HistoryIcon}
      size={20}
    />{/if}<Icon icon={ArrowDown01Icon} size={13} />
{/snippet}

<div
  bind:this={root}
  class="dock"
  data-shortcut={surface.activeShortcut?.id}
  data-active={active}
  data-open={visible}
  style:--available={`${available}px`}
  onfocusout={(event) => {
    if (event.relatedTarget instanceof Node && root.contains(event.relatedTarget)) return;
    surface.blurred();
  }}
>
  <div class="bar" data-glass-text>
    <SearchField
      size="page"
      label={surface.activeShortcut
        ? m.search_shortcut_label({ name: surface.activeShortcut.name })
        : m.search_web()}
      placeholder={m.search_web_short()}
      value={surface.query}
      bind:ref={input}
      oninput={surface.changed}
      onsubmit={() => surface.submit()}
      inputProps={{
        role: "combobox",
        "aria-controls": "newtab-search-results",
        "aria-expanded": visible,
        "aria-autocomplete": "both",
        "aria-activedescendant":
          visible && surface.selectedIndex >= 0
            ? `newtab-search-results-option-${surface.selectedIndex}`
            : undefined,
        maxlength: 2048,
        spellcheck: false,
        autocapitalize: "off",
        autocorrect: "off",
        // Room for the clear control, which is placed over the field rather
        // than threaded through the shared primitive for one caller's sake.
        style: surface.query ? "padding-inline-end: 40px" : undefined,
        onkeydown: keydown,
        onfocus: () => {
          measure();
          surface.focused();
        },
        oncompositionstart: surface.compositionStart,
        oncompositionend: (event) => surface.compositionEnd(event.currentTarget.value),
      }}
    >
      {#snippet lead()}<span class="lead-group">
          {#if MenuView}<MenuView
              label={scopeLabels[scope]()}
              entries={scopeEntries}
              triggerClass="scope-btn"
              contentClass="portal-menu"
              returnFocus={() => false}
              onselect={pickMenu}
              bind:open={scopeOpen}
              trigger={scopeTrigger}
            />{:else}<button
              type="button"
              class="scope-btn"
              aria-label={scopeLabels[scope]()}
              aria-haspopup={loadMenu ? "menu" : undefined}
              onpointerenter={() => loadScopeMenu()}
              onfocus={() => loadScopeMenu()}
              onclick={() => loadScopeMenu(true)}>{@render scopeTrigger()}</button
            >{/if}<span class="divider" aria-hidden="true"></span>
        </span>{/snippet}
    </SearchField>
    {#if surface.query}
      <span class="clear">
        <IconButton
          icon={Cancel01Icon}
          label={m.panel_clear_search()}
          onclick={() => {
            surface.changed("");
            input?.focus();
          }}
        />
      </span>
    {/if}
    <button
      type="button"
      class="submit"
      aria-label={m.search_web()}
      onclick={() => surface.submit()}
    >
      <Icon icon={ArrowRight01Icon} size={17} />
    </button>
  </div>

  {#if visible}
    <div
      class="sheet"
      data-measured={measured}
      style:block-size={contentHeight ? `min(${contentHeight}px, var(--available))` : undefined}
      out:fade={{ duration: reducedMotion() ? 0 : 120 }}
    >
      <div class="scroll">
        <div class="content" bind:this={content}>
          {#if surface.failed || surface.error !== "none"}
            <div class="failure" role="alert">
              {surface.error === "too_long" ? m.panel_query_too_long() : m.panel_action_failed()}
              <button type="button" onclick={surface.retry}>{m.panel_retry()}</button>
            </div>
          {/if}
          {#if surface.empty}<p class="empty">{m.panel_no_results()}</p>{/if}
          <ResultList
            rows={surface.rows}
            selected={surface.selectedId}
            query={surface.answered}
            listId="newtab-search-results"
            busy={surface.pending}
            variant="suggest"
            bind:ref={list}
            onhover={surface.hover}
            onrun={surface.activate}
          />
        </div>
      </div>
    </div>
  {/if}
</div>

<style>
  .dock {
    position: relative;
    inline-size: 100%;
    text-align: start;
  }

  /* One glass for the field, its list and its menu: a thin contour over the
     page, denser once there are words in it, and solid where the person asks
     for no transparency. */
  .dock,
  :global(.portal-menu) {
    --portal-glass: color-mix(in srgb, var(--color-raised) 60%, transparent);
    --portal-rest: color-mix(in srgb, var(--color-raised) 26%, transparent);
    --portal-hover: color-mix(in srgb, var(--color-raised) 18%, transparent);
    --portal-shadow: var(--shadow-portal-center);
  }

  :global(:root[data-theme="light"]) .dock,
  :global(:root[data-theme="light"] .portal-menu) {
    --portal-glass: color-mix(in srgb, var(--color-raised) 66%, transparent);
    --portal-rest: color-mix(in srgb, var(--color-float) 55%, transparent);
    --portal-hover: color-mix(in srgb, var(--color-float) 69%, transparent);
  }

  :global(.newtab.wall) .dock {
    --portal-rest: var(--portal-glass);
    --portal-hover: var(--portal-glass);
  }

  /* Solid outranks every theme and picture variation above. */
  :global(:root[data-material="none"]) .dock,
  :global(:root[data-material="none"] .portal-menu) {
    --portal-glass: var(--color-raised) !important;
    --portal-rest: var(--color-raised) !important;
    --portal-hover: var(--color-raised) !important;
  }

  /* A picture of the person's own may be white: in the dark theme the glass
     closes up until the quiet words read over it. */
  :global(:root:not([data-theme="light"]) .newtab.wall) .dock,
  :global(:root:not([data-theme="light"]):has(.newtab.wall) .portal-menu) {
    --portal-glass: color-mix(in srgb, var(--color-raised) 82%, transparent);
  }

  .bar {
    --color-muted: color-mix(in srgb, var(--color-text) 78%, transparent);
    --color-faint: var(--color-muted);

    position: relative;
    display: flex;
    align-items: center;
    gap: 15px;
    block-size: calc(var(--u) + 26px);
    padding-inline: 13px;
    border-radius: 0 0 var(--radius-portal) var(--radius-portal);
    background: var(--portal-rest);
    backdrop-filter: blur(24px);
    box-shadow: inset 0 0 0 1px var(--color-border);
    transition:
      background-color 0.2s,
      box-shadow 0.2s;
  }

  .bar:hover {
    background: var(--portal-hover);
  }

  /* A new tab opens with the caret already here: focus alone only firms the
     contour, so the field stays as light as it rests. */
  .bar:focus-within {
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--color-text) 22%, transparent);
  }

  .dock:is([data-active="true"], [data-open="true"]) .bar {
    background: var(--portal-glass);
    backdrop-filter: blur(40px);
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--color-text) 26%, transparent);
  }

  :global(.newtab[data-upper="false"]) .bar {
    block-size: calc(var(--u) + 22px);
    border-radius: var(--radius-portal);
  }

  .lead-group {
    display: flex;
    flex: none;
    align-items: center;
    gap: 8px;
  }

  .divider {
    flex: none;
    inline-size: 1px;
    block-size: 20px;
    background: var(--color-border);
  }

  :global(.scope-btn) {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    gap: 8px;
    block-size: 39px;
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-text);
    cursor: default;
    transition:
      background-color 0.14s,
      color 0.14s;
  }

  :global(.scope-btn:hover) {
    background: var(--color-fill-hover);
  }

  :global(.scope-btn .search-r) {
    color: var(--newtab-control);
    transition: color 0.18s ease;
  }

  :global(.scope-btn:hover .search-r) {
    color: var(--color-text);
  }

  :global(.scope-btn svg:last-child) {
    color: var(--color-muted);
  }

  /* The shared field inside the portal is only its words: the portal carries
     the shape and material, so the field draws none of its own. */
  .dock .bar :global(.ui-search[data-size]),
  .dock .bar :global(.ui-search[data-size]:hover),
  .dock .bar :global(.ui-search[data-size]:focus-within) {
    flex: 1;
    min-width: 0;
    block-size: 82%;
    min-height: 0;
    padding-inline: 0;
    gap: 15px;
    border-radius: 0;
    background: transparent;
    box-shadow: none;
  }

  .dock .bar :global(.ui-search[data-size] input) {
    block-size: 100%;
    font-size: calc(1em + 4px);
    letter-spacing: -0.02em;
  }

  .clear {
    display: flex;
    flex: none;
    align-items: center;
  }

  .submit {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 38px;
    block-size: 38px;
    min-inline-size: 38px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-portal-button);
    background: var(--color-fill-hover);
    color: var(--color-muted);
    cursor: default;
    visibility: hidden;
    opacity: 0;
    scale: 0.8;
    transition:
      background-color 0.16s,
      color 0.16s,
      opacity 0.16s,
      visibility 0.16s,
      scale var(--motion-fast) var(--ease-smooth);
  }

  /* The combined scope/engine menu, capped like the sheet below it. */
  :global(.portal-menu) {
    background: var(--portal-glass);
    backdrop-filter: blur(40px);
    box-shadow: var(--portal-shadow);
    max-block-size: min(420px, var(--bits-dropdown-menu-content-available-height, 420px));
  }

  /* The arrow is there only once there is something to send. */
  .dock[data-active="true"] .submit,
  .dock[data-active="true"] .submit:hover {
    visibility: visible;
    opacity: 1;
    scale: 1;
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  .dock[data-active="true"] .submit:active {
    scale: 0.95;
  }

  /* The suggestion sheet under the portal, the same glass as the field above
     it, opening with a short settle from the field's edge. */

  /* Quiet words and marks come up over the glass, and the chosen row is a
     light wash of the text's own ink. */
  .sheet {
    --color-muted: color-mix(in srgb, var(--color-text) 78%, transparent);
    --color-faint: var(--color-muted);
    --color-accent-text: var(--color-muted);
    --row-radius: var(--radius-suggest-row);
    --gap: 8px;

    position: absolute;
    inset-block-start: calc(100% + var(--gap));
    inset-inline: 0;
    z-index: 1;
    max-block-size: var(--available);
    overflow: hidden;
    border-radius: var(--radius-suggest);
    background: var(--portal-glass);
    backdrop-filter: blur(40px);
    box-shadow: var(--portal-shadow);
    transform-origin: 50% 0;
    animation: sheet-in 160ms ease-out backwards;
  }

  /* The glide is the one wash under the chosen row. */
  :global(:root) .dock .sheet :global(.row.suggest.selected) {
    background: transparent;
  }

  .sheet :global(.suggest .glide) {
    background: color-mix(in srgb, var(--color-text) 9%, transparent);
  }

  /* The height goes straight for each answer as it lands, longer or
     shorter, in one long settle that picks up from wherever it is when the
     next answer comes mid-way. */
  .sheet[data-measured="true"] {
    transition: block-size var(--motion-slow) var(--ease-emphasized);
  }

  @keyframes sheet-in {
    from {
      opacity: 0;
      translate: 0 -6px;
      scale: 0.98;
    }
  }

  .scroll {
    max-block-size: var(--available);
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  /* Padding lives on the measured element so the animated height accounts for
     it. */
  .content {
    padding: 6px;
  }

  .empty {
    margin: 0;
    padding: 22px 12px;
    color: var(--color-faint);
    font-size: 13px;
    text-align: center;
  }

  .failure {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 8px 10px;
    color: var(--color-danger);
    font-size: 12px;
  }

  .failure button {
    padding: 5px 10px;
    border: 0;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-text);
    cursor: default;
  }

  @media (prefers-reduced-motion: reduce) {
    .sheet {
      animation: none;
    }

    .sheet[data-measured="true"] {
      transition: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .sheet {
    animation: none;
  }

  :global(:root[data-reduce-motion="true"]) .sheet[data-measured="true"] {
    transition: none;
  }

  @media (prefers-reduced-transparency: reduce) {
    .dock,
    :global(.portal-menu) {
      --portal-glass: var(--color-raised) !important;
      --portal-rest: var(--color-raised) !important;
      --portal-hover: var(--color-raised) !important;
    }
  }

  @media (forced-colors: active) {
    .dock,
    :global(.portal-menu) {
      --portal-glass: Canvas !important;
      --portal-rest: Canvas !important;
      --portal-hover: Canvas !important;
    }

    .bar,
    .sheet,
    :global(.portal-menu) {
      border: 1px solid CanvasText;
      backdrop-filter: none !important;
    }
  }
</style>
