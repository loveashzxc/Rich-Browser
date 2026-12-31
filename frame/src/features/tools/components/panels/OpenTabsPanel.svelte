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

  type Run = { folder: { name: string; color: string | null | undefined } | null; tabs: TabView[] };
  /** Tabs of one folder that stand together are drawn as one. */
  let runs = $derived.by(() => {
    const nodes = tabs.sidebarNodes();
    const found: (Run & { id: string | null })[] = [];
    for (const tab of list) {
      const id =
        nodes.find((node) => node.kind.type === "tab" && node.kind.tab_id === tab.id)?.parent_id ??
        null;
      const last = found.at(-1);
      if (last && last.id === id) {
        last.tabs.push(tab);
        continue;
      }
      const kind = nodes.find((node) => node.id === id)?.kind;
      const folder =
        kind?.type === "folder" ? { name: kind.name, color: kind.appearance?.color } : null;
      found.push({ id, folder, tabs: [tab] });
    }
    return found;
  });
</script>

{#snippet row(tab: TabView)}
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
{/snippet}

<PanelFrame icon={SidebarLeftIcon} title={m.open_tabs()} {onclose}>
  <div class="folio-results">
    {#each runs as run (run.tabs[0]!.id)}
      {#if run.folder}
        <div
          class="folder rich-folder-hue"
          role="group"
          aria-label={run.folder.name}
          data-folder-color={run.folder.color}
        >
          <div class="rows">
            {#each run.tabs as tab (tab.id)}{@render row(tab)}{/each}
          </div>
          <span class="folder-name" aria-hidden="true" title={run.folder.name}
            >{run.folder.name}</span
          >
        </div>
      {:else}
        {#each run.tabs as tab (tab.id)}{@render row(tab)}{/each}
      {/if}
    {/each}
  </div>
</PanelFrame>

<style>
  .folio-results {
    overflow-y: auto;
    min-height: 0;
    container-type: inline-size;
  }

  .folio-row {
    position: relative;
    min-height: 30px;
    border-radius: var(--radius-panel-row);
  }

  /* The tab in front: a plate, a mark and a heavier name, so it is not the
     colour alone that says it. */
  .folio-row[aria-current] {
    background: var(--color-accent-soft);
    font-size: 13px;
    font-weight: 600;
  }

  .folio-row[aria-current]::before,
  .folder::before {
    content: "";
    position: absolute;
    inset-inline-start: 0;
    inline-size: 2px;
    border-radius: var(--radius-capsule);
  }

  .folio-row[aria-current]::before {
    inset-block-start: calc(50% - 7px);
    block-size: 14px;
    background: var(--color-accent);
  }

  .folder {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: var(--radius-panel-row);
    background: color-mix(
      in srgb,
      var(--folder-color, var(--color-label-secondary)) 12%,
      transparent
    );
  }

  .folder::before {
    inset-block: 9px;
    background: var(--folder-color, var(--color-label-secondary));
  }

  /* Clear of the folder's own line. */
  .folder .folio-row[aria-current]::before {
    inset-inline-start: 4px;
  }

  .rows {
    flex: 1;
    min-inline-size: 0;
  }

  .folder-name {
    flex: 0 1 auto;
    max-inline-size: 34%;
    padding-inline: 8px 11px;
    overflow: hidden;
    color: var(--folder-color, var(--color-label-secondary));
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  @container (width < 260px) {
    .folder-name {
      display: none;
    }
  }

  @media (forced-colors: active) {
    .folio-row[aria-current]::before {
      background: Highlight;
    }
  }
</style>
