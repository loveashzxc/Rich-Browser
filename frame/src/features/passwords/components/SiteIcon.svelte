<script lang="ts">
  import { favicons } from "$domain/favicons";
  import FavIcon from "$shared/ui/FavIcon";
  import { siteName } from "../lib/site";

  /** The icon the browser already holds for a site, or its first letter.
   *  Nothing is asked of the network for it. */
  let { origin, size = 32 }: { origin: string; size?: number } = $props();
  const mark = $derived(favicons.forPage(origin));
</script>

<span class="site" style:--size={`${size}px`} aria-hidden="true">
  {#if mark}
    <FavIcon image={mark.image} tone={mark.tone} size={Math.round(size * 0.6)} lit />
  {:else}
    {siteName(origin).slice(0, 1).toUpperCase()}
  {/if}
</span>

<style>
  .site {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: var(--size);
    block-size: var(--size);
    border-radius: var(--radius-control);
    background: var(--color-fill);
    font-weight: 650;
  }
</style>
