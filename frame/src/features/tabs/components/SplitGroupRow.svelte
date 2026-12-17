<script lang="ts">
  import type { TabView } from "$shared/ipc/bindings";
  import TabRow from "./TabRow.svelte";
  import TabChip from "./TabChip.svelte";
  import * as m from "$shared/i18n/messages";
  import { ArrowDataTransferHorizontalIcon } from "@hugeicons/core-free-icons";
  import IconButton from "$shared/ui/IconButton";
  import { tabs as tabDomain } from "$domain/tabs";

  let {
    tabs,
    activeId,
    selectedIds = [],
    splitting,
    closable = true,
    horizontal = false,
    motionKey,
    class: className = "",
    onSelect,
    onClose,
    onContextMenu,
    onPointerDown,
    onPointerMove,
    onPointerUp,
    onPointerCancel,
  }: {
    tabs: TabView[];
    activeId: string | null;
    selectedIds?: readonly string[];
    splitting: boolean;
    closable?: boolean;
    horizontal?: boolean;
    motionKey?: string;
    class?: string;
    onSelect: (id: string, event: MouseEvent) => void;
    onClose: (id: string) => void;
    onContextMenu: (event: MouseEvent, tab: TabView) => void;
    onPointerDown: (event: PointerEvent, tab: TabView) => void;
    onPointerMove: (event: PointerEvent) => void;
    onPointerUp: (event: PointerEvent) => void;
    onPointerCancel: (event: PointerEvent) => void;
  } = $props();

  let holdsActive = $derived(tabs.some((tab) => tab.id === activeId));
  const pinned = $derived(
    new Set(
      tabDomain
        .sidebarNodes()
        .flatMap((node) =>
          node.section === "pinned" && node.kind.type === "tab" ? [node.kind.tab_id] : [],
        ),
    ),
  );
  let swapping = $state(false);
  async function swap() {
    const [first, second] = tabs;
    if (swapping || tabs.length !== 2 || !first || !second) return;
    swapping = true;
    try {
      await tabDomain.swapSplitPair(first.id, second.id);
    } finally {
      swapping = false;
    }
  }
</script>

<!--
  One split group reads as a single object: the members share an enclosure and
  a hairline seam, so the pairing is visible without a badge or a label.
-->
<li
  data-motion-key={motionKey}
  data-split-group
  class={[
    "split-row overflow-hidden rounded-row transition-[box-shadow] duration-[var(--motion-fast)]",
    horizontal && "split-row-horizontal",
    className,
  ]}
  class:bg-fill={!holdsActive}
  class:shadow-raised={holdsActive}
>
  <ul class="split-row-tabs" role="list" aria-label={m.tab_split_group()}>
    {#each tabs as tab, index (tab.id)}
      {#if horizontal}
        <TabChip
          {tab}
          pinned={pinned.has(tab.id)}
          closable={closable && !pinned.has(tab.id)}
          active={tab.id === activeId}
          selected={selectedIds.includes(tab.id)}
          multiSelecting={selectedIds.length >= 2}
          splitCandidate={splitting && tab.id !== activeId}
          {onSelect}
          {onClose}
          {onContextMenu}
          {onPointerDown}
          {onPointerMove}
          {onPointerUp}
          {onPointerCancel}
        />
      {:else}
        <TabRow
          {tab}
          grouped
          closable={closable && !pinned.has(tab.id)}
          class={index > 0 ? "border-s border-border" : ""}
          active={tab.id === activeId}
          selected={selectedIds.includes(tab.id)}
          multiSelecting={selectedIds.length >= 2}
          splitCandidate={splitting && tab.id !== activeId}
          {onSelect}
          {onClose}
          {onContextMenu}
          {onPointerDown}
          {onPointerMove}
          {onPointerUp}
          {onPointerCancel}
        />
      {/if}
    {/each}
  </ul>
  {#if tabs.length === 2}
    <IconButton
      icon={ArrowDataTransferHorizontalIcon}
      label={m.tab_split_swap()}
      size={14}
      buttonSize={24}
      disabled={swapping}
      onclick={() => void swap()}
    />
  {/if}
</li>

<style>
  .split-row {
    display: flex;
    align-items: center;
    min-inline-size: 0;
  }

  .split-row-tabs {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    flex: 1;
    min-inline-size: 0;
  }

  .split-row-horizontal .split-row-tabs {
    display: flex;
  }

  .split-row-horizontal .split-row-tabs > :global(li:not(.top-tab-pinned)) {
    flex: 1;
    min-inline-size: 0;
  }

  .split-row-horizontal .split-row-tabs > :global(li + li) {
    border-inline-start: 1px solid var(--color-border);
  }
</style>
