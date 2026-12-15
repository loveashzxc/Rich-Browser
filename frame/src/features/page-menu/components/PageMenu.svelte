<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { keymap } from "$domain/keymap";
  import { pageMenu } from "$domain/page-menu";
  import { hidePanel, showPanel } from "$session/tab-layout.svelte";
  import * as m from "$shared/i18n/messages";
  import PointMenu from "$shared/ui/Menu/PointMenu.svelte";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { menuEntries } from "../lib/entries";

  const owner = {};
  /** A menu's outside-press and focus layers arm a moment after it mounts. One
   *  taken away before that would leave them armed on the document. */
  const ARMED_MS = 30;

  let menu = $state.raw(pageMenu.current());
  let since = 0;

  function shortcut(...ids: string[]): string | undefined {
    for (const id of ids) {
      const keys = keymap.all().find((entry) => entry.id === id)?.accelerator;
      if (keys) return acceleratorKeys(keys, false).join("+");
    }
    return undefined;
  }

  onMount(() => {
    void pageMenu.init().catch(() => pageMenu.dispose());
  });
  onDestroy(() => {
    hidePanel(owner);
    pageMenu.dispose();
  });
  $effect(() => {
    const next = pageMenu.current();
    if (!next) hidePanel(owner);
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

<!-- A menu that cannot be drawn gives pages the engine's own back. -->
<svelte:boundary onerror={() => pageMenu.dispose()}>
  {#if menu}{@const request = menu.request}{#key request}
      <PointMenu
        label={m.page_menu_label()}
        entries={menuEntries(menu.items, shortcut)}
        at={{ x: menu.x ?? 0, y: menu.y ?? 0 }}
        material="opaque"
        onselect={(id) => pageMenu.choose(request, Number(id))}
        onclose={(refocus) => pageMenu.close(request, refocus)}
        onplace={(panel) => {
          // One native has ended must not lift the page's cut again.
          if (pageMenu.current()?.request === request) showPanel(owner, panel);
        }}
      />
    {/key}{/if}
  {#snippet failed()}{/snippet}
</svelte:boundary>
