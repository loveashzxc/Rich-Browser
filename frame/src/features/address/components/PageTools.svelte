<script lang="ts">
  import { settle } from "$domain/operations";
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import VideoGlyph from "$shared/ui/VideoMark/Glyph.svelte";
  import Translation from "./Translation.svelte";

  let {
    url,
  }: {
    /** The site page in front, if there is one. */
    url: string | null;
  } = $props();

  // The name says what the press does; the tab's own state says it is done.
  const video = $derived(tabs.activeTab()?.video);
  const label = $derived(video === "window" ? m.video_window_back() : m.video_window());
</script>

{#if video}
  <button
    type="button"
    class="video"
    aria-label={label}
    title={label}
    aria-pressed={video === "window" || undefined}
    onclick={() => void settle(commands.tabVideoWindow(tabs.activeId() ?? ""))}
    ><VideoGlyph width={16} /></button
  >
{/if}
{#if /^https?:/.test(url ?? "")}<Translation />{/if}

<style>
  /* As its neighbour, the translator, is drawn. */
  .video {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 32px;
    block-size: 32px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-panel-field);
    background: none;
    color: inherit;
    cursor: pointer;
  }

  .video:hover {
    background: var(--translation-hover);
  }

  .video:focus-visible {
    outline: 2px solid var(--translation-accent);
    outline-offset: 2px;
  }

  .video[aria-pressed="true"] {
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }
</style>
