<script lang="ts">
  import { Globe02Icon, SidebarLeftIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type { TabView } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import { favicons } from "$domain/favicons";
  import FavIcon from "$shared/ui/FavIcon";
  import PanelFrame from "./PanelFrame.svelte";

  let {
    title,
    onclose,
    onactivate,
  }: {
    /** What a tab is called on screen, in the interface's language. */
    title: (tab: TabView) => string;
    onclose: () => void;
    onactivate?: (id: string) => void;
  } = $props();
  let list = $derived(tabs.tabs());
  let active = $derived(tabs.activeId());
</script>

<PanelFrame icon={SidebarLeftIcon} title={m.open_tabs()} {onclose}>
  <div class="folio-results">
    {#each list as tab (tab.id)}
      {@const mark = favicons.mark(tab.icon, tab.url)}
      <button
        type="button"
        class="folio-row"
        aria-current={tab.id === active || undefined}
        onclick={() => {
          if (onactivate) onactivate(tab.id);
          else tabs.activate(tab.id);
          onclose();
        }}
      >
        <span class="folio-glyph"
          ><FavIcon
            image={mark?.image ?? null}
            tone={mark?.tone}
            size={16}
            lit
            fallback={Globe02Icon}
          /></span
        ><span>{title(tab).trim() || tab.url || m.untitled_tab()}</span>
      </button>
    {/each}
  </div>
</PanelFrame>

<style>
  .folio-results {
    overflow-y: auto;
    min-height: 0;
  }
</style>
