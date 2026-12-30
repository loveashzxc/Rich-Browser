<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { onMount, type Snippet } from "svelte";
  import {
    Cancel01Icon,
    FlashIcon,
    HelpCircleIcon,
    IncognitoIcon,
    Key01Icon,
    Logout01Icon,
    PuzzleIcon,
    Settings02Icon,
    SidebarLeftIcon,
    UserCircleIcon,
    PaintBoardIcon,
    UserIcon,
  } from "@hugeicons/core-free-icons";
  import { modeLabel } from "$shared/lib/performance-modes";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { commands } from "$shared/ipc/bindings";
  import * as tools from "$session/tools.svelte";
  import type { ToolKind } from "$session/tools.svelte";
  import { preferences } from "$domain/preferences";
  import { tabs } from "$domain/tabs";
  import { drawn, profiles } from "$domain/profiles";
  import Disclosure from "$shared/ui/Disclosure";
  import Icon from "$shared/ui/Icon";
  import ProfileAvatar from "$shared/ui/ProfileAvatar";
  import { RECORD_TOOLS, SHELF_TOOLS, toolPresentation } from "../lib/dock-tools";
  import NoticePip from "./NoticePip.svelte";
  import { keymap } from "$domain/keymap";
  import { acceleratorKeys } from "$shared/lib/accelerator";

  let {
    compact = false,
    roomy = false,
    menu = false,
    warning,
    account,
    mark,
    ontabs,
    onpasswords,
    onPanelOpen,
    onPanelClose,
  }: {
    compact?: boolean;
    roomy?: boolean;
    warning?: Snippet;
    /** The Rich account, under the wide menu's head. */
    account?: Snippet<[close: (event: MouseEvent) => void]>;
    /** Drawn over the profile circle. */
    mark?: Snippet;
    /** The wide named menu the top band opens over the page, instead of the
     *  rail's glyph stack: profile, the kept places, the extra tools, then
     *  help, settings and quit. The column and rail keep the stack. */
    menu?: boolean;
    /** Opens the open-tabs panel, anchored to the profile case. */
    ontabs?: (anchor?: HTMLElement | null) => void;
    /** Opens the saved passwords, for the wide menu's row. */
    onpasswords?: () => void;
    /** Told while the stack hangs from a band too shallow to hold it, with
     *  the panel to cut over the page while it hangs from the band. */
    onPanelOpen?: (panel: HTMLElement | null) => void;
    onPanelClose?: () => void;
  } = $props();
  // Down a rail alone the stack is glyphs; with a tool or Work beside the
  // rail it has room to name them, as in the full column.
  const glyphs = $derived(compact && !roomy);
  onMount(() => {
    void profiles.retain();
    return () => {
      profiles.release();
      unplaceMenu();
    };
  });
  // The wide menu hangs from the band like every floating panel (the approved
  // place()): its top is the band's bottom + 3 and its height stops 12px short
  // of the window's bottom, whatever the density makes the band. Measured on
  // open and on resize, never a fixed coordinate.
  let menuCleanup: (() => void) | null = null;
  function unplaceMenu() {
    menuCleanup?.();
    menuCleanup = null;
  }
  function placeMenu(panel: HTMLElement | null) {
    unplaceMenu();
    if (!panel || !menu) return;
    const band = panel.closest<HTMLElement>("[data-top-chrome]");
    const root = panel.parentElement;
    if (!band || !root) return;
    const apply = () => {
      const top = Math.round(band.getBoundingClientRect().bottom) + 3;
      const gap = Math.max(0, top - Math.round(root.getBoundingClientRect().bottom));
      panel.style.top = `calc(100% + ${gap}px)`;
      panel.style.maxHeight = `${Math.max(0, window.innerHeight - top - 12)}px`;
    };
    apply();
    const onResize = () => apply();
    window.addEventListener("resize", onResize);
    menuCleanup = () => window.removeEventListener("resize", onResize);
  }
  const name = $derived(tabs.profile()?.name ?? profiles.current()?.name ?? "");
  const others = $derived(profiles.inPrivate() ? [] : profiles.others());
  const privately = $derived(profiles.inPrivate() || tabs.profile()?.kind === "incognito");
  /** The private window is open behind the regular tabs, and this brings it back. */
  const aside = $derived(profiles.privateAside());
  const privateLabel = $derived(aside ? m.private_return() : m.browse_incognito_window());
  /** The avatar the profile chose; a private window shows none. */
  const face = $derived.by(() => {
    const current = profiles.current();
    return !privately && current && current.avatar.revision > 0 ? drawn(current) : null;
  });
  // A tool whose feature is off is not offered here either.
  const shelf = $derived<ToolKind[]>([...SHELF_TOOLS.filter((kind) => preferences.enabled(kind))]);
  const groups = $derived([shelf, RECORD_TOOLS].filter((group) => group.length > 0));
  // Rows settle in nearest the case first, so each counts from the bottom:
  // Settings, the tools, then who you are.
  const toolRows = $derived(groups.reduce((sum, group) => sum + group.length, 0));
  const headStep = $derived(menu ? 9 + shelf.length : toolRows + 1);
  // The wide menu's kept places, in the order a person looks for them.
  const menuMain: ToolKind[] = ["bookmarks", "history", "downloads"];
  const status = $derived(m.folio_local());
  const quit = () => void getCurrentWindow().close();
  const caseButton = (from: Element) =>
    from.closest(".ui-disclosure")?.querySelector<HTMLElement>(":scope > button") ?? null;
  function pick(kind: ToolKind, event?: MouseEvent) {
    const anchor = event ? caseButton(event.currentTarget as Element) : null;
    if (tools.activeTool() === kind) tools.close();
    else tools.open(kind, anchor);
  }
  function closeStack(event: MouseEvent) {
    const trigger = caseButton(event.currentTarget as Element);
    trigger?.click();
    trigger?.focus({ preventScroll: true });
  }
  let currentMode = $derived(modeLabel(preferences.value("performance.memory")));
  // Each row says its key, so the menu teaches the way past itself.
  function keysFor(command: string) {
    const accelerator = keymap.all().find((entry) => entry.id === command)?.accelerator;
    return accelerator ? acceleratorKeys(accelerator, false).join("+") : null;
  }
  const named = (label: string, keys: string | null) => (keys ? `${label}  ${keys}` : label);
  const run = (id: string) => void commands.runCommand(id).catch(() => {});
  // The full menu stays one gesture away, where a Mac user reaches for
  // everything else a control can do.
  function nativeMenu(event: MouseEvent) {
    event.preventDefault();
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    void commands.toolsMenuPopup(rect.left, rect.top);
  }
</script>

{#snippet row(
  icon: typeof UserIcon,
  label: string,
  keys: string | null,
  step: number,
  onclick: (event: MouseEvent) => void,
  current = false,
)}
  <button
    type="button"
    role="menuitem"
    class="ui-menu-item shelf-item"
    style:--step={step}
    title={glyphs ? named(label, keys) : undefined}
    aria-label={glyphs ? label : undefined}
    aria-current={current || undefined}
    {onclick}
  >
    <span class="ui-menu-icon"><Icon {icon} size={16} /></span>
    {#if !glyphs}<span>{label}</span>{#if keys}<span class="shelf-keys">{keys}</span>{/if}{/if}
  </button>
{/snippet}

{#snippet me(size: number)}{#if face}<ProfileAvatar view={face} {size} />{:else if size >= 29}<span
      class="person-glyph"
      aria-hidden="true"><Icon icon={UserCircleIcon} size={29} /></span
    >{:else}<span class="avatar" style:--size={`${size}px`} aria-hidden="true"
      ><Icon icon={UserIcon} size={Math.round(size * 0.58)} strokeWidth={1.8} /></span
    >{/if}{/snippet}

<!--
  The foot of the column is you: the profile this window browses as, opening
  onto what belongs to it, stacked on demand. A click opens the stack rising
  out of the avatar, nearest first, the way a stack opens from the Dock;
  nothing opens on hover. Its head is a switcher: you, which opens your
  profiles in Settings, and the others beside you, one click away, with a
  private window last. At rail width the stack is glyphs, each named by its
  tooltip.
-->
<div
  class="shelf"
  data-compact={compact}
  data-glyphs={glyphs}
  data-menu={menu}
  data-morph="profile"
  role="presentation"
  oncontextmenu={nativeMenu}
>
  <Disclosure
    label={name ? `${m.dock_tools()} — ${name}` : m.dock_tools()}
    menu
    triggerClass={["case", tools.activeTool() !== null && "case-lit"].filter(Boolean).join(" ")}
    panelClass="shelf-stack sidebar-softens"
    onopen={(panel) => {
      placeMenu(panel);
      onPanelOpen?.(panel);
    }}
    onclose={() => {
      unplaceMenu();
      onPanelClose?.();
    }}
  >
    {#snippet trigger()}{#if menu && !face && name}<span class="band-initial"
          >{Array.from(name.trim())[0]?.toLocaleUpperCase()}</span
        >{:else if face}<ProfileAvatar view={face} size={compact ? 36 : 40} />{:else}<Icon
          icon={UserIcon}
          size={compact ? 16 : 17}
          strokeWidth={1.7}
        />{/if}{@render mark?.()}{#if warning}<span class="warning-dot" aria-hidden="true"
        ></span>{/if}{#if compact}<NoticePip />{/if}{/snippet}
    {#if menu}<div class="shelf-panel-head">
        <span class="shelf-panel-icon"><Icon icon={UserCircleIcon} size={20} /></span><b
          >{m.import_profile()}</b
        ><button type="button" class="shelf-close" aria-label={m.tool_close()} onclick={closeStack}
          ><Icon icon={Cancel01Icon} size={16} /></button
        >
      </div>{/if}
    <div class="shelf-head" role="presentation" style:--step={headStep}>
      <button
        type="button"
        role="menuitem"
        class="ui-menu-item shelf-me"
        title={glyphs ? `${name} — ${m.browse_profile_settings()}` : m.browse_profile_settings()}
        aria-label={`${name} — ${m.browse_profile_settings()}`}
        onclick={() => run("settings.profiles")}
      >
        {@render me(glyphs ? 24 : menu ? 29 : 22)}
        {#if !glyphs}<span class="shelf-me-text"
            ><span class="shelf-me-name">{name}</span>{#if menu && status}<span
                class="shelf-me-status">{status}</span
              >{/if}</span
          >{/if}
      </button>
      {#if menu}<button
          type="button"
          class="shelf-chip"
          role="menuitem"
          title={m.section_appearance()}
          aria-label={m.section_appearance()}
          onclick={(event) => tools.open("appearance", caseButton(event.currentTarget))}
          ><Icon icon={PaintBoardIcon} size={17} /></button
        >{/if}
      {#if others.length > 0 || !privately}<div class="shelf-chips" role="presentation">
          {#each others as profile (profile.id)}
            <button
              type="button"
              role="menuitem"
              class="shelf-chip"
              title={profile.name}
              aria-label={m.profiles_menu_label({ name: profile.name })}
              onclick={() => void profiles.switchTo(profile.id)}
              ><ProfileAvatar view={drawn(profile)} size={20} /></button
            >
          {/each}
          {#if !privately}<button
              type="button"
              role="menuitem"
              class="shelf-chip shelf-private"
              data-after-others={others.length > 0 || undefined}
              data-aside={aside || undefined}
              title={named(privateLabel, keysFor("window.newPrivate"))}
              aria-label={privateLabel}
              onclick={() => run("window.newPrivate")}
              ><Icon icon={IncognitoIcon} size={16} strokeWidth={1.7} /></button
            >{/if}
        </div>{/if}
    </div>
    {#if menu}
      <div class="shelf-rule" role="separator"></div>
      {@render account?.(closeStack)}
      {@render warning?.()}
      {@render row(SidebarLeftIcon, m.open_tabs(), null, 9, (event) =>
        ontabs?.(caseButton(event.currentTarget as Element)),
      )}
      {#each menuMain as kind, index (kind)}
        {@const view = toolPresentation(kind)}
        {@render row(
          view.icon,
          view.label(),
          keysFor(`tool.${kind}`),
          8 - index,
          (event) => pick(kind, event),
          tools.activeTool() === kind,
        )}
      {/each}
      {@render row(PuzzleIcon, m.section_extensions(), null, 5, (event) =>
        tools.open("extensions", caseButton(event.currentTarget as Element)),
      )}
      {#if onpasswords}{@render row(Key01Icon, m.menu_passwords(), null, 5, onpasswords)}{/if}
      <div class="shelf-heading" role="presentation">{m.menu_more_tools()}</div>
      {#each shelf as kind, index (kind)}
        {@const view = toolPresentation(kind)}
        {@render row(
          view.icon,
          view.label(),
          keysFor(`tool.${kind}`),
          4 - index,
          (event) => pick(kind, event),
          tools.activeTool() === kind,
        )}
      {/each}
      <div class="shelf-rule" role="separator"></div>
      {@render row(FlashIcon, m.section_performance(), currentMode, 2, (event) =>
        tools.open("performance", caseButton(event.currentTarget as Element)),
      )}
      {@render row(
        Settings02Icon,
        m.command_browser_settings(),
        keysFor("browser.settings"),
        1,
        () => run("browser.settings"),
      )}
      <div class="shelf-rule" role="separator"></div>
      {@render row(HelpCircleIcon, m.native_help(), null, 0, () => run("settings.about"))}
      {@render row(Logout01Icon, m.menu_quit(), null, 0, quit)}
    {:else}
      {#each groups as group, at (at)}
        {@const before = groups.slice(0, at).reduce((sum, earlier) => sum + earlier.length, 0)}
        <div class="shelf-rule" role="separator"></div>
        {#each group as kind, index (kind)}
          {@const view = toolPresentation(kind)}
          {@render row(
            view.icon,
            view.label(),
            keysFor(`tool.${kind}`),
            toolRows - before - index,
            (event) => pick(kind, event),
            tools.activeTool() === kind,
          )}
        {/each}
      {/each}
      <div class="shelf-rule" role="separator"></div>
      {@render row(
        Settings02Icon,
        m.command_browser_settings(),
        keysFor("browser.settings"),
        0,
        () => run("browser.settings"),
      )}
    {/if}
  </Disclosure>
</div>

<style>
  .shelf {
    --shelf-stagger: 22ms;

    position: relative;
    z-index: 20;
    flex: none;
  }

  /* You, at the head of the row: lit the way the current tab is, with light
     caught only along its top edge, and round where every kept site is
     square, so it reads as yours rather than as one more site. */
  .shelf :global(.case) {
    position: relative;
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    margin-inline: 2px;
    border: 0;
    border-radius: var(--radius-capsule);
    background: var(--row-active);
    box-shadow: var(--shine-top);
    color: var(--color-label-secondary);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      scale var(--motion-slow) var(--ease-spring);
  }

  .shelf :global(.case:hover),
  .shelf :global(.case[data-state="open"]),
  .shelf :global(.case.case-lit) {
    background: var(--row-pressed);
    color: var(--color-text);
  }

  .shelf :global(.case:active) {
    scale: 0.94;
    transition-duration: var(--motion-instant);
  }

  /* A chosen picture fills the lit circle; its light still catches the top. */
  .shelf :global(.case .profile-avatar) {
    pointer-events: none;
  }

  .shelf :global(.case:has(.profile-avatar)::after) {
    position: absolute;
    border-radius: inherit;
    box-shadow: var(--shine-top);
    content: "";
    inset: 0;
    pointer-events: none;
  }

  /* The approved person row: a bare 29px account glyph in the key colour. */
  .person-glyph {
    display: grid;
    flex: none;
    place-items: center;
    color: var(--color-accent-text);
  }

  /* The account glyph where no picture has been chosen, small. */
  .avatar {
    display: grid;
    flex: none;
    width: var(--size);
    height: var(--size);
    border-radius: var(--radius-capsule);
    background: var(--row-active);
    box-shadow: var(--shine-top);
    color: var(--color-label-secondary);
    place-items: center;
  }

  /* The stack rises out of the case rather than dropping from it, and never
     past the window: a short one scrolls its rows instead. */
  .shelf :global(.shelf-stack) {
    top: auto;
    bottom: calc(100% + 8px);
    min-width: min(232px, calc(var(--sidebar-width, 320px) - 8px));
    max-height: calc(100vh - 120px);
    overflow-y: auto;
    overscroll-behavior: contain;
    transform-origin: bottom left;
    scale: 0.98;
    transition:
      opacity var(--motion-fast) var(--ease-smooth),
      scale var(--motion-fast) var(--ease-smooth),
      translate var(--motion-fast) var(--ease-smooth),
      visibility 0s linear var(--motion-fast);
  }

  /* Named beside a narrow rail, the stack keeps its own width and spills
     over whatever stands beside the rail. */
  .shelf[data-compact="true"][data-glyphs="false"] :global(.shelf-stack) {
    min-width: 232px;
    max-width: none;
  }

  .shelf :global(.shelf-stack[data-open="true"]) {
    scale: 1;
    transition:
      opacity var(--motion-base) var(--ease-smooth),
      scale var(--motion-page) var(--ease-smooth),
      translate var(--motion-page) var(--ease-smooth),
      visibility 0s;
  }

  .shelf :global(.shelf-stack:not([data-open="true"])) {
    translate: 0 6px;
  }

  /* As the wide menu (the band's profile, in either tab layout) the case stands in the band at the window's top,
     so its stack drops below the band instead of rising through the strip.
     The shelf there is the wide menu, not the rail's glyph column. */
  .shelf[data-menu="true"] :global(.shelf-stack) {
    top: calc(100% + 8px);
    bottom: auto;
    inset-inline: auto 0;
    scale: none;
    width: min(320px, calc(100vw - 18px));
    max-width: none;
    padding: calc(4px + var(--g));
    border-radius: var(--radius-aside);
  }

  /* One short motion for the whole panel, as every panel on the band has. */
  .shelf[data-menu="true"] :global(.shelf-stack[data-open="true"]) {
    scale: none;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      translate var(--motion-fast) var(--ease-out),
      visibility 0s;
  }

  /* The approved profile panel's heading and person rows. */
  .shelf-panel-head {
    display: flex;
    align-items: center;
    gap: 11px;
    min-height: calc(var(--u) + 7px);
    padding: 0 0 7px 9px;
    user-select: none;
  }

  .shelf-panel-head b {
    flex: 1;
    font-size: 16px;
    font-weight: 600;
    letter-spacing: -0.025em;
  }

  .shelf-panel-icon {
    display: grid;
    place-items: center;
    flex: none;
    color: var(--color-accent-text);
  }

  .shelf-close {
    display: grid;
    place-items: center;
    flex: none;
    width: var(--u);
    height: var(--u);
    min-width: var(--u);
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-text);
    cursor: default;
    outline: none;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      scale var(--motion-fast) var(--ease-smooth);
  }

  .shelf-close:hover {
    background: var(--color-fill-hover);
  }

  .shelf-close:active {
    scale: 0.95;
  }

  .shelf-close:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .shelf[data-menu="true"] :global(.shelf-me) {
    margin: 0 5px;
    padding: 8px 3px;
  }

  .shelf[data-menu="true"] :global(.shelf-item) {
    min-height: var(--u);
    padding: var(--g) 10px;
    gap: 11px;
    border-radius: var(--radius-control);
  }

  .shelf[data-menu="true"] :global(.shelf-stack:not([data-open="true"])) {
    translate: 0 -6px;
  }

  .shelf[data-menu="true"] :global(.case) :global(.profile-avatar) {
    inline-size: 100%;
    block-size: 100%;
  }

  /* Who you are, and who else you could be. */
  .shelf-head {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .shelf-me {
    flex: 1;
    min-width: 0;
    min-height: 34px;
    border: 0;
    background: transparent;
    font: inherit;
    text-align: start;
  }

  .shelf-me-name {
    overflow: hidden;
    color: var(--color-text);
    font-size: var(--text-body);
    font-weight: 600;
    letter-spacing: -0.005em;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shelf-me-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    text-align: start;
  }

  .shelf-me-status {
    overflow: hidden;
    font-size: var(--text-label);
    color: color-mix(in srgb, var(--color-text) 78%, transparent);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shelf-heading {
    margin: 6px 9px 3px;
    padding-top: 8px;
    border-top: 1px solid var(--color-border);
    font-size: 12px;
    font-weight: 500;
    color: color-mix(in srgb, var(--color-text) 78%, transparent);
  }

  .shelf-chips {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    padding-inline-end: 2px;
  }

  .shelf-chip {
    display: grid;
    width: 28px;
    height: 28px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    outline: none;
    place-items: center;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      color var(--motion-instant) var(--ease-smooth),
      scale var(--motion-base) var(--ease-spring);
  }

  .shelf-chip:hover,
  .shelf-chip:focus-visible {
    background: var(--row-active);
    color: var(--color-text);
  }

  .shelf-chip:focus-visible {
    box-shadow: inset 0 0 0 1.5px var(--color-text);
  }

  .shelf-chip:active {
    scale: 0.92;
    background: var(--row-pressed);
  }

  /* Open and set aside: lit, so the way back reads as a way back. */
  .shelf-private[data-aside] {
    background: var(--row-active);
    color: var(--color-accent-text);
  }

  /* A private window is not another of your profiles: a hairline keeps it
     apart from them. */
  .shelf-private[data-after-others] {
    position: relative;
    margin-inline-start: 7px;
  }

  .shelf-private[data-after-others]::before {
    position: absolute;
    width: 1px;
    height: 14px;
    background: var(--color-border);
    content: "";
    inset-inline-start: -5px;
  }

  .shelf :global(.shelf-item) {
    min-height: 32px;
    padding-block: 4px;
    width: 100%;
    border: 0;
    background: transparent;
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
  }

  /* A caption, not a keycap: the key belongs to the row and steps forward
     with it when the row is pointed at. */
  .shelf-keys {
    margin-inline-start: auto;
    padding-inline-start: 24px;
    color: var(--color-faint);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.02em;
    transition: color var(--motion-instant) var(--ease-smooth);
  }

  .shelf[data-menu="true"] .shelf-keys {
    color: color-mix(in srgb, var(--color-text) 78%, transparent);
  }

  .shelf :global(.shelf-item:hover .shelf-keys),
  .shelf :global(.shelf-item:focus-visible .shelf-keys) {
    color: var(--color-muted);
  }

  .shelf :global(:is(.shelf-item, .shelf-me):hover),
  .shelf :global(:is(.shelf-item, .shelf-me):focus-visible) {
    outline: none;
    background: var(--row-active);
  }

  .shelf :global(:is(.shelf-item, .shelf-me):active) {
    background: var(--row-pressed);
  }

  .shelf :global(.shelf-item[aria-current="true"] .ui-menu-icon) {
    color: var(--color-accent-text);
  }

  /* Each row settles in behind the one below it, so the stack reads as
     unfolding from the case instead of arriving as a block. */
  .shelf :global(.shelf-stack[data-open="true"] :is(.shelf-item, .shelf-head)) {
    animation: shelf-item-in var(--motion-page) var(--ease-smooth) both;
    animation-delay: calc(var(--step) * var(--shelf-stagger));
  }

  .shelf[data-menu="true"] :global(.shelf-stack[data-open="true"] :is(.shelf-item, .shelf-head)) {
    animation: none;
  }

  /* stylelint-disable-next-line keyframes-name-pattern -- Svelte's global prefix. */
  @keyframes -global-shelf-item-in {
    from {
      opacity: 0;
      translate: 0 6px;
    }
  }

  .shelf-rule {
    height: 1px;
    margin: 6px 9px 3px;
    background: var(--color-border);
  }

  /* At rail width: a square plate like every other rail item, and a stack
     of glyphs just wide enough for them, you and the others first. */
  .shelf[data-compact="true"] :global(.case) {
    width: 36px;
    height: 36px;
    margin-inline: 0;
  }

  /* Centred on the 40px case: four points either side of it. The rail's marks
     and header lie behind it, so it is near-solid rather than glass. */
  .shelf[data-glyphs="true"] :global(.shelf-stack) {
    background: color-mix(in srgb, var(--color-float) 96%, transparent);
    inset-inline-start: -4px;
    min-width: 0;
    width: 48px;
  }

  .shelf[data-glyphs="true"] .shelf-head,
  .shelf[data-glyphs="true"] .shelf-chips {
    flex-direction: column;
    gap: 2px;
    padding: 0;
  }

  .shelf[data-glyphs="true"] .shelf-me {
    flex: none;
    justify-content: center;
    width: 100%;
    padding-inline: 0;
  }

  .shelf[data-glyphs="true"] .shelf-chip {
    width: 36px;
    height: 32px;
    border-radius: calc(var(--radius-menu) - var(--menu-pad));
  }

  .shelf[data-glyphs="true"] .shelf-private[data-after-others] {
    margin: 7px 0 0;
  }

  .shelf[data-glyphs="true"] .shelf-private[data-after-others]::before {
    width: 14px;
    height: 1px;
    inset-block-start: -4px;
    inset-inline-start: 11px;
  }

  .shelf[data-glyphs="true"] :global(.shelf-item) {
    justify-content: center;
    padding-inline: 0;
  }

  @media (forced-colors: active) {
    .shelf :global(.case.case-lit) {
      border: 1px solid Highlight;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .shelf {
      --shelf-stagger: 0ms;
    }

    .shelf :global(.shelf-stack) {
      transition-delay: 0s;
    }
  }

  :global(:root[data-reduce-motion="true"]) .shelf {
    --shelf-stagger: 0ms;
  }

  :global(:root[data-reduce-motion="true"]) .shelf :global(.shelf-stack) {
    transition-delay: 0s;
  }

  .warning-dot {
    position: absolute;
    top: 0;
    right: 0;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--color-accent);
    pointer-events: none;
  }

  .band-initial {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    border-radius: 50%;
    background: var(--color-fill-hover);
    color: var(--color-text);
    font-size: 13px;
    font-weight: 500;
  }

  /* In the band the case is a citizen of the row, not of the rail: a circle
     2px inside a button's square all round, so it keeps the buttons' step. */
  :global([data-top-chrome]) .shelf[data-compact="true"] :global(.case) {
    width: calc(var(--u) - 4px);
    height: calc(var(--u) - 4px);
    margin-inline: 2px;
  }
</style>
