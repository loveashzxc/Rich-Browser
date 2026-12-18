<script lang="ts" generics="Menu extends { request: number; x: number | null; y: number | null }">
  /** Draws one menu at a time from whoever asks for it, over the page. */
  import { onDestroy, untrack, type Snippet } from "svelte";
  import * as attention from "$session/attention.svelte";
  import { hideMenu, showMenu } from "$session/menu-overlay";
  import type { MenuEntry } from "$shared/ui/Menu";
  import PointMenu from "$shared/ui/Menu/PointMenu.svelte";

  let {
    label,
    shown,
    entries,
    head,
    onselect,
    onclose,
    onfail,
  }: {
    label: string;
    shown: Menu | null;
    entries: (menu: Menu) => MenuEntry[];
    head?: Snippet<[Menu]>;
    onselect: (menu: Menu, id: string) => void;
    onclose: (menu: Menu, refocus: boolean) => void;
    /** The menu cannot be drawn. */
    onfail: () => void;
  } = $props();

  const owner = {};
  /** A menu's outside-press and focus layers arm a moment after it mounts. One
   *  taken away before that would leave them armed on the document. */
  const ARMED_MS = 30;

  let menu = $state.raw(untrack(() => shown));
  let since = 0;

  onDestroy(() => hideMenu(owner));
  // A sidebar that is only out for the pointer stays while its menu is open,
  // though the pointer has moved from the one to the other.
  $effect(() => {
    if (!shown) return;
    const under = document.elementFromPoint(shown.x ?? 0, shown.y ?? 0);
    if (under?.closest(".browser-sidebar[data-peek]")) return attention.hold();
  });
  $effect(() => {
    const next = shown;
    if (!next) hideMenu(owner);
    const settle = () => {
      menu = next;
      since = performance.now();
    };
    const early = untrack(() => menu) ? ARMED_MS - (performance.now() - since) : 0;
    if (early <= 0) {
      settle();
      return;
    }
    const timer = setTimeout(settle, early);
    return () => clearTimeout(timer);
  });
</script>

{#snippet menuHead(open: Menu)}{@render head?.(open)}{/snippet}

<svelte:boundary
  onerror={() => {
    hideMenu(owner);
    onfail();
  }}
>
  {#if menu}{@const open = menu}{#key open.request}
      <PointMenu
        {label}
        entries={entries(open)}
        at={{ x: open.x ?? 0, y: open.y ?? 0 }}
        material="opaque"
        onselect={(id) => onselect(open, id)}
        onclose={(refocus) => onclose(open, refocus)}
        onplace={(panel) => {
          // One that is already over must not lift the page's cut again.
          if (shown?.request === open.request) showMenu(owner, panel);
        }}
      >
        {#snippet head()}{@render menuHead(open)}{/snippet}
      </PointMenu>
    {/key}{/if}
  {#snippet failed()}{/snippet}
</svelte:boundary>
