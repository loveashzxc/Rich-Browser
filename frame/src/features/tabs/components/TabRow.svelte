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
    tiled = false,
    active,
    selected = false,
    multiSelecting = false,
    depth = 0,
    closable = true,
    hidden = false,
    class: className = "",
    splitCandidate,
    onSelect,
    onClose,
    onContextMenu,
    onPointerDown,
    onPointerMove,
    onPointerUp,
    onPointerCancel,
  }: {
    /** This row's place in the launch cascade. */
    cascade?: number;
    tab: TabView;
    cover?: SplitMark;
    folderColor?: string;
    splitMark?: SplitMark;
    /** Drawn as its mark alone, among other marks. */
    tiled?: boolean;
    active: boolean;
    selected?: boolean;
    multiSelecting?: boolean;
    depth?: number;
    closable?: boolean;
    hidden?: boolean;
    class?: string;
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
  // supplies no icon, and the row should say which.
  let fallback = $derived(tabMark(tab));
  const useDisplayTitle = $derived(isNewTab(tab) || !!tab.custom_title);
  let labelClass = $derived(useDisplayTitle ? "sr-only" : "tab-label");
  const indent = $derived(8 + Math.min(depth, 8) * 13);
  const name = $derived(tabTitle(tab) || m.untitled_tab());
  // One contour runs around neighbours shown side by side, with one mark for
  // them all.
  const joined = $derived(splitMark !== undefined && splitMark !== "detached");
  const members = $derived(tabs.splitGroup()?.members ?? []);
  const seamed = $derived(!joined || splitMark === (members.length === 2 ? "start" : "end"));
</script>

<li
  {hidden}
  data-motion-key={`tab:${tab.id}`}
  data-plate={joined ? undefined : ""}
  data-zephium-tab-id={tab.id}
  data-zephium-tab-url={tab.url ?? ""}
  data-zephium-projection-revision={tab.projection_revision}
  data-audio-host
  class={["browse-tab", "rich-folder-hue", "tab-thread tab-thread-vertical", className]}
  data-folder-color={folderColor}
  data-cover={cover}
  data-pane={splitMark ? tabs.paneIndex(tab.id) : undefined}
  data-split-mark={splitMark}
  style:--tab-indent={indent + "px"}
  data-selected={active}
  data-multi-selected={selected || undefined}
  data-split-candidate={splitCandidate}
  data-cascade={cascade < CASCADE_ROWS || undefined}
  style:--cascade={cascade}
>
  {#if tab.audio?.can_mute}
    <AudioControl
      audio={tab.audio}
      size={16}
      offset={indent}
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
      ? tabs.closesSplitByClick(tab.id)
        ? m.tab_split_alt_separate()
        : m.tab_split_alt_click()
      : tab.content === "local_file"
        ? name
        : undefined}
    aria-current={active ? "page" : undefined}
    aria-pressed={multiSelecting ? selected : undefined}
    aria-label={splitMark ? [name, m.tab_split_group()].join(" — ") : name}
    oncontextmenu={(event) => onContextMenu(event, tab)}
    onpointerdown={(event) => onPointerDown(event, tab)}
    onpointermove={onPointerMove}
    onpointerup={onPointerUp}
    onpointercancel={onPointerCancel}
    onclick={(event) => onSelect(tab.id, event)}
    {...closable ? closeOnMiddleClick(() => onClose(tab.id)) : {}}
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
    <span data-zephium-tab-label class={labelClass}>{tab.title}</span>{#if useDisplayTitle}<span
        class="tab-label"
        aria-hidden="true">{tabTitle(tab)}</span
      >{/if}
  </button>
  {#if tab.audio}
    <AudioControl
      audio={tab.audio}
      size={16}
      offset={indent}
      place={tab.audio.can_mute ? "narrow" : "corner"}
      onToggle={(muted) => void tabs.setMuted(tab.id, muted)}
      onVolume={(percent) => void tabs.setVolume(tab.id, percent)}
    />
  {/if}
  {#if tab.capture || tab.video === "window"}
    <span class="tab-status" style:margin-inline-end={closable ? "28px" : "4px"}>
      {#if tab.video === "window"}<VideoMark />{/if}
      {#if tab.capture}
        <CaptureControl
          site={tab.url ?? tab.title}
          capture={tab.capture}
          onOpen={(x, y) => tabs.openMediaMenu(tab.id, x, y)}
        />
      {/if}
    </span>
  {/if}
  {#if closable}
    <button
      type="button"
      aria-label={m.close_named_tab({ title: tabTitle(tab) || m.untitled_tab() })}
      title={m.close_tab()}
      class="tab-close"
      onclick={closeTab}
    >
      <Icon icon={Cancel01Icon} size={12} />
    </button>
  {/if}
  {#if splitMark && tiled}
    <span class="split-badge"
      ><SplitGlyph count={members.length} current={members.indexOf(tab.id)} size={12} /></span
    >
  {:else if splitMark && seamed}
    <SplitSeam id={tab.id} {joined} />
  {/if}
</li>

<style>
  /*
    The close control is absolutely positioned rather than reserved in the
    layout. Reserving it cost 28px of every row permanently to a button that
    is invisible until hover, which at 240px is the difference between a
    readable title and one that dies mid-word.
  */
  .browse-tab {
    position: relative;
    display: flex;
    align-items: center;
    height: var(--row-sidebar);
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

  /* On a folder's tinted ground the quiet ink of the light theme is too pale. */
  :global(:root[data-theme="light"])
    .browse-tab[data-cover]:not([data-selected="true"], [data-multi-selected], :hover) {
    color: var(--color-label-secondary);
  }

  .browse-tab[hidden] {
    display: none;
  }

  .browse-tab:not([data-selected="true"]):hover {
    background: var(--row-hover);
    color: var(--color-text);
  }

  /* The current row takes the same quiet plate as the strip. */
  .browse-tab[data-selected="true"] {
    background: var(--row-current);
    color: var(--row-current-text);
    font-weight: 500;
  }

  .browse-tab[data-split-candidate="true"] {
    box-shadow: inset 0 0 0 1px var(--color-accent);
  }

  .browse-tab[data-multi-selected="true"],
  .browse-tab[data-multi-selected="true"]:hover {
    background: color-mix(in srgb, var(--color-accent) 16%, var(--row-active));
    box-shadow: inset 0 0 0 1px var(--color-accent);
    color: var(--color-text);
  }

  .browse-tab[data-multi-selected="true"][data-selected="true"] {
    box-shadow: inset 0 0 0 2px var(--color-accent);
  }

  .tab-open {
    display: flex;
    flex: 1;
    align-items: center;
    align-self: stretch;
    gap: 10px;
    min-width: 0;
    padding-inline: var(--tab-indent) 4px;
    border: 0;
    border-radius: inherit;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: start;
    cursor: default;
  }

  /* The ring sits inside the row: outside it, it would collide with the
     rows above and below at a 4px gap. */
  .tab-open:focus-visible {
    outline-offset: -2px;
  }

  /*
    A title clipped with an ellipsis reads as a failure; the same title
    dissolving into the row's edge reads as a deliberate edge. The fade is
    always applied — on a short title the gradient falls past the last glyph,
    so it costs nothing and needs no overflow measurement.
  */
  .tab-label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    transition: margin-inline-end var(--motion-fast) var(--ease-out);
  }

  /* While the close control shows, the title dissolves before it rather than
     running underneath it. */
  .browse-tab:is(:hover, :focus-within) .tab-label,
  .browse-tab[data-selected="true"]:has(.tab-close) .tab-label,
  :global([data-close-buttons="always"]) .browse-tab:has(.tab-close) .tab-label {
    margin-inline-end: 22px;
  }

  .tab-status {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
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
    border-radius: var(--radius-inset);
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
  .tab-close:focus-visible {
    opacity: 1;
  }

  .browse-tab[data-selected="true"] .tab-close,
  .browse-tab:hover .tab-close {
    opacity: 1;
  }

  @media (forced-colors: active) {
    .browse-tab[data-multi-selected="true"] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }

    .tab-label {
      mask-image: none;
    }
  }

  .browse-tab[data-selected="true"]::before {
    content: "";
    position: absolute;
    inset-inline-start: 2px;
    top: 50%;
    translate: 0 -50%;
    width: 2px;
    height: 42%;
    border-radius: 3px;
    background: var(--color-key-soft);
    pointer-events: none;
  }
</style>
