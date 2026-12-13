<script lang="ts">
  import { PuzzleIcon, Search01Icon, Settings02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { webext } from "$domain/webext";
  import { untrack } from "svelte";
  import Icon from "$shared/ui/Icon";
  import Switch from "$shared/ui/Switch";
  import PanelFrame from "./PanelFrame.svelte";

  let { onclose, onsettings }: { onclose: () => void; onsettings?: () => void } = $props();
  let query = $state("");
  let available = $derived(webext.isAvailable());
  let shown = $derived(
    webext
      .list()
      .filter((extension) =>
        extension.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()),
      ),
  );

  $effect(() => {
    if (!untrack(() => webext.isAvailable()) && webext.list().length === 0) {
      void webext.refresh();
    }
  });
</script>

<PanelFrame icon={PuzzleIcon} title={m.section_extensions()} {onclose}>
  <label class="folio-filter">
    <Icon icon={Search01Icon} size={14} /><input
      type="search"
      aria-label={m.resource_search()}
      placeholder={m.resource_search()}
      maxlength={1024}
      bind:value={query}
    />
  </label>
  <div class="folio-results">
    {#if !available}<p class="folio-empty">{m.webext_empty_title()}</p>
    {:else if shown.length === 0}<p class="folio-empty">
        {query.trim() ? m.resource_refine_search() : m.webext_empty_title()}
      </p>
    {:else}
      {#each shown as extension (extension.id)}
        <div class="folio-entry">
          <span class="folio-glyph"><Icon icon={PuzzleIcon} size={18} /></span><span
            class="folio-name">{extension.name}</span
          ><Switch
            label={extension.name}
            labelHidden
            checked={extension.enabled}
            onchange={(enabled) => void webext.setEnabled(extension.id, enabled)}
          />
        </div>
      {/each}
    {/if}
  </div>
  <button
    type="button"
    class="folio-row"
    onclick={() => {
      onsettings?.();
      onclose();
    }}
  >
    <span class="folio-glyph"><Icon icon={Settings02Icon} size={16} /></span><span
      >{m.command_browser_settings()}</span
    >
  </button>
</PanelFrame>

<style>
  .folio-results {
    overflow-y: auto;
    min-height: 0;
  }

  .folio-entry {
    display: flex;
    align-items: center;
    gap: 11px;
    min-height: var(--u);
    padding: calc(var(--g) + 3px) 10px;
    border-radius: var(--radius-control);
  }

  .folio-entry:hover {
    background: var(--color-fill-hover);
  }

  .folio-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
