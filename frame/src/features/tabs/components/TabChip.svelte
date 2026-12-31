<script lang="ts" module>
  // Rows past the first screenful share the last beat anyway; leaving them
  // out of the entrance keeps launch from animating hundreds of layers.
  const CASCADE_ROWS = 15;
</script>

<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import { isNewTab, tabMark, tabTitle } from "../lib/tab-icon";
  import type { TabView } from "$shared/ipc/bindings";
  import FavIcon from "$shared/ui/FavIcon";
  import { favicons } from "$domain/favicons";
  import Icon from "$shared/ui/Icon";
  import CaptureControl from "$shared/ui/CaptureControl";
  import AudioControl from "$shared/ui/AudioControl";
  import VideoMark from "$shared/ui/VideoMark";
  import { tabs } from "$domain/tabs";
  import { preferences } from "$domain/preferences";
  import SplitGlyph from "$shared/ui/SplitGlyph";
  import SplitSeam from "./SplitSeam.svelte";
  import type { SplitMark } from "../lib/sidebar-model";
  import { closeOnMiddleClick } from "../lib/middle-click";

  let {
    cascade = 0,
    tab,
    cover,
    folderColor,
    splitMark,
    active,
    selected = false,
    multiSelecting = false,
    pinned = false,
    closable = true,
    splitCandidate,
    onSelect,
    onClose,
    onContextMenu,
    onPointerDown,
    onPointerMove,
    onPointerUp,
    onPointerCancel,
  }: {
    /** This chip's place in the launch cascade. */
    cascade?: number;
    tab: TabView;
    cover?: SplitMark;
    folderColor?: string;
    splitMark?: SplitMark;
    active: boolean;
    selected?: boolean;
    multiSelecting?: boolean;
    /** Pinned tabs stand as their mark alone, with no label or close control. */
    pinned?: boolean;
    closable?: boolean;
    splitCandidate: boolean;
    onSelect: (id: string, event: MouseEvent) => void;
    onClose: (id: string) => void;
    onContextMenu: (event: MouseEvent, tab: TabView) => void;
    onPointerDown: (event: PointerEvent, tab: TabView) => void;
    onPointerMove: (event: PointerEvent) => void;
    onPointerUp: (event: PointerEvent) => void;
    onPointerCancel: (event: PointerEvent) => void;
  } = $props();

  function closeTab(event: MouseEvent) {
    event.stopPropagation();
    onClose(tab.id);
  }

  // A tab with no page yet is a different thing from a page whose site simply
  // supplies no icon, and the chip should say which.
  let fallback = $derived(tabMark(tab));
  let name = $derived(tabTitle(tab) || m.untitled_tab());
  // One contour runs around neighbours shown side by side; the plate of the
  // current one is then the tab alone, and one mark stands for them all.
  const joined = $derived(splitMark !== undefined && splitMark !== "detached");
  const members = $derived(tabs.splitGroup()?.members ?? []);
  // What a tab too narrow for its title keeps beside the site's mark.
  const marks = $derived.by(() => {
    if (tab.capture || tab.video === "window") return "capture";
    if (tab.audio) return "audio";
    const always = preferences.value("tabs.close-button") === "always";
    return always && closable && !pinned ? "close" : undefined;
  });
  const seamed = $derived(!joined || splitMark === (members.length === 2 ? "start" : "end"));
</script>

<!--
  One tab across the top strip. The presentation sentinels are the row's,
  exactly as the sidebar's: native resolves the tab by id and verifies its
  url and revision through this element before revealing page content.
-->
<li
  data-motion-key={`tab:${tab.id}`}
  data-plate={joined ? undefined : ""}
  data-zephium-tab-id={tab.id}
  data-zephium-tab-url={tab.url ?? ""}
  data-zephium-projection-revision={tab.projection_revision}
  data-audio-host
  class={["top-tab", "tab-thread", "rich-folder-hue", pinned && "top-tab-pinned"]}
  data-cover={cover}
  data-pane={splitMark ? tabs.paneIndex(tab.id) : undefined}
  data-split-mark={splitMark}
  data-folder-color={folderColor}
  data-selected={active}
  data-multi-selected={selected || undefined}
  data-split-candidate={splitCandidate}
  data-cascade={cascade < CASCADE_ROWS || undefined}
  data-marks={marks}
  style:--cascade={cascade}
>
  {#if tab.audio?.can_mute && !pinned}
    <AudioControl
      audio={tab.audio}
      size={16}
      place="inline"
      onToggle={(muted) => void tabs.setMuted(tab.id, muted)}
      onVolume={(percent) => void tabs.setVolume(tab.id, percent)}
    />
  {/if}
  <button
    type="button"
    class="tab-open"
    data-plate={joined ? "" : undefined}
    title={tabs.canSplitByClick(tab.id)
      ? [
          name,
          tabs.closesSplitByClick(tab.id) ? m.tab_split_alt_separate() : m.tab_split_alt_click(),
        ].join(" — ")
      : name}
    aria-current={active ? "page" : undefined}
    aria-pressed={multiSelecting ? selected : undefined}
    aria-label={splitMark ? [name, m.tab_split_group()].join(" — ") : name}
    oncontextmenu={(event) => onContextMenu(event, tab)}
    onpointerdown={(event) => onPointerDown(event, tab)}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerCancel}
    onclick={(event) => onSelect(tab.id, event)}
    {...closable && !pinned ? closeOnMiddleClick(() => onClose(tab.id)) : {}}
  >
    <FavIcon
      image={favicons.image(tab.icon)}
      tone={favicons.tone(tab.icon)}
      loading={tab.loading}
      size={16}
      lit={active}
      {fallback}
      notched={!!tab.audio}
    />
    {#if pinned || isNewTab(tab) || tab.custom_title}<span data-zephium-tab-label class="sr-only"
        >{tab.title}</span
      >{#if !pinned}<span class="tab-label" aria-hidden="true">{tabTitle(tab)}</span
        >{/if}{:else}<span data-zephium-tab-label class="tab-label">{tab.title}</span>{/if}
  </button>
  {#if tab.audio}
    <AudioControl
      audio={tab.audio}
      size={16}
      offset={splitMark === "start" ? 10 : 8}
      place={tab.audio.can_mute && !pinned ? "narrow" : "corner"}
      onToggle={(muted) => void tabs.setMuted(tab.id, muted)}
      onVolume={(percent) => void tabs.setVolume(tab.id, percent)}
    />
  {/if}
  {#if tab.capture || tab.video === "window"}
    <span class="tab-status" style:margin-inline-end={closable && !pinned ? "26px" : "2px"}>
      {#if tab.video === "window"}<VideoMark badge={pinned} />{/if}
      {#if tab.capture}
        <CaptureControl
          badge
          site={tab.url ?? tab.title}
          capture={tab.capture}
          onOpen={(x, y) => tabs.openMediaMenu(tab.id, x, y)}
        />
      {/if}
    </span>
  {/if}
  {#if closable && !pinned}
    <button
      type="button"
      aria-label={m.close_named_tab({ title: name })}
      title={m.close_tab()}
      class="tab-close"
      onclick={closeTab}
    >
      <Icon icon={Cancel01Icon} size={13} />
    </button>
  {/if}
  {#if splitMark && pinned}
    <span class="split-badge"
      ><SplitGlyph count={members.length} current={members.indexOf(tab.id)} size={12} /></span
    >
  {:else if splitMark && seamed}
    <SplitSeam id={tab.id} {joined} />
  {/if}
</li>

<style>
  .top-tab {
    position: relative;
    display: flex;
    align-items: center;
    min-width: 0;
    height: var(--u);
    container-type: inline-size;
    border-radius: var(--radius-row);
    color: var(--canvas-quiet, color-mix(in srgb, var(--color-text) 66%, transparent));
    font-size: var(--sidebar-row-text);
    font-weight: 400;
    letter-spacing: -0.005em;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out),
      color var(--motion-base) var(--ease-out);
  }

  .top-tab-pinned {
    background: var(--row-hover);
    flex: none;
    width: var(--u);
  }

  .top-tab:not([data-selected="true"]):hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  .top-tab[data-selected="true"] {
    background: var(--row-current);
    color: var(--row-current-text);
    font-weight: 500;
  }

  /* The current tab's soft key bar at its leading edge; a pinned current
     tab carries the same colour along its foot instead. */
  .top-tab[data-selected="true"]:not(.top-tab-pinned)::before {
    content: "";
    position: absolute;
    inset-inline-start: 2px;
    top: 50%;
    translate: 0 -50%;
    width: 2px;
    height: 42%;
    border-radius: 3px;
    background: var(--color-key-soft);
  }

  .top-tab[data-selected="true"].top-tab-pinned {
    box-shadow: inset 0 -2px var(--color-key-soft);
  }

  .top-tab[data-split-candidate="true"] {
    box-shadow: inset 0 0 0 1px var(--color-accent);
  }

  .tab-open {
    display: flex;
    flex: 1;
    align-items: center;
    align-self: stretch;
    gap: 8px;
    min-width: 0;
    padding-inline: 8px;
    border: 0;
    border-radius: inherit;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: default;
  }

  .top-tab-pinned .tab-open {
    justify-content: center;
    padding-inline: 0;
  }

  .top-tab[data-multi-selected="true"],
  .top-tab[data-multi-selected="true"]:hover {
    background: color-mix(in srgb, var(--color-accent) 16%, var(--color-page));
    box-shadow: inset 0 0 0 1px var(--color-accent);
  }

  .top-tab[data-multi-selected="true"][data-selected="true"] {
    box-shadow: inset 0 0 0 2px var(--color-accent);
  }

  .tab-open:focus-visible {
    outline-offset: -2px;
  }

  /* The same dissolving title as the sidebar row: it ends before the close
     control rather than running underneath it, and costs nothing on a short
     title. */
  .tab-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  :global([data-close-buttons="always"]) .top-tab:has(.tab-close) .tab-label,
  .top-tab:is(:hover, :focus-within, [data-selected="true"]):has(.tab-close) .tab-label {
    margin-inline-end: 20px;
  }

  .tab-status {
    display: flex;
    flex: none;
    align-items: center;
  }

  .tab-close {
    position: absolute;
    inset-inline-end: 5px;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 21px;
    height: 21px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-faint);
    opacity: 0;
    cursor: default;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .tab-close:hover {
    background: var(--row-pressed);
    color: var(--color-text);
  }

  :global([data-close-buttons="always"]) .tab-close,
  .tab-close:focus-visible,
  .top-tab:hover .tab-close,
  .top-tab:focus-within .tab-close,
  .top-tab[data-selected="true"] .tab-close {
    opacity: 1;
  }

  /* Too narrow for a title worth reading, a tab other than the current one
     stands as its mark alone. The strip decides how narrow a tab may get. */
  @container (width < 84px) {
    .top-tab:not([data-selected="true"], [data-split-mark]) .tab-label {
      display: none;
    }

    .top-tab:not([data-selected="true"], [data-split-mark]) .tab-open {
      justify-content: center;
      padding-inline: 0;
    }

    .top-tab:not([data-selected="true"], [data-split-mark]) .tab-close {
      inset-inline: 0;
      margin: auto;
    }

    /* The close control takes the mark's place. Under the pointer it waits a
       moment, so that a press made straight away still chooses the tab. */
    .top-tab:not([data-selected="true"], [data-split-mark], [data-marks]):hover:has(.tab-close)
      .tab-open
      > :global([data-favicon]) {
      opacity: 0;
      animation: mark-stays 300ms;
    }

    .top-tab:not([data-selected="true"], [data-split-mark], [data-marks]):hover .tab-close {
      animation: close-waits 300ms;
    }

    .top-tab:not([data-selected="true"], [data-split-mark], [data-marks]):focus-within:has(
        .tab-close
      )
      .tab-open
      > :global([data-favicon]) {
      opacity: 0;
      animation: none;
    }

    .top-tab:not([data-selected="true"], [data-split-mark], [data-marks]):focus-within .tab-close {
      animation: none;
    }

    /* Where the mark has to stay in sight, beside a sound or a recording or a
       close control that always shows, the two stand side by side. */
    .top-tab[data-marks]:not([data-selected="true"], [data-split-mark]) .tab-open {
      justify-content: flex-start;
      padding-inline-start: 8px;
    }

    .top-tab[data-marks]:not([data-selected="true"], [data-split-mark]) .tab-close {
      width: 17px;
      margin: 0;
      inset-inline: auto 3px;
    }
  }

  @keyframes mark-stays {
    0%,
    99% {
      opacity: 1;
    }
  }

  @keyframes close-waits {
    0%,
    99% {
      opacity: 0;
      pointer-events: none;
    }
  }

  @media (forced-colors: active) {
    .top-tab[data-multi-selected="true"] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }

    .top-tab[data-selected="true"]:not([data-multi-selected="true"]) {
      outline: 1px solid Highlight;
      outline-offset: -1px;
    }

    .tab-label {
      mask-image: none;
    }
  }
</style>
