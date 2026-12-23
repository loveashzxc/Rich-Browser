<script lang="ts">
  import FavIcon from "../FavIcon/FavIcon.svelte";

  let {
    image,
    tone,
    name,
    size = 18,
  }: {
    image: ImageData | null;
    tone?: "dark" | "light" | "mid";
    /** The site's host: its first letter stands in, always in one colour. */
    name: string;
    size?: number;
  } = $props();

  const HUES = ["rose", "amber", "violet", "coral", "green", "blue"];
  let letter = $derived([...name.replace(/^www\./u, "")][0]?.toUpperCase() ?? "");
  let hue = $derived(
    HUES[[...name].reduce((sum, c) => (sum * 31 + c.codePointAt(0)!) >>> 0, 0) % HUES.length],
  );
</script>

{#if image}<FavIcon {image} {tone} {size} lit />{:else}<span
    class="letter"
    style:--mark={`var(--color-mark-${hue})`}
    style:--mark-size={`${size}px`}
    aria-hidden="true">{letter}</span
  >{/if}

<style>
  .letter {
    display: grid;
    flex: none;
    place-items: center;
    width: var(--mark-size);
    height: var(--mark-size);
    border-radius: calc(var(--mark-size) * 0.3);
    background: color-mix(in srgb, var(--mark) 14%, transparent);
    color: var(--mark);
    font-size: calc(var(--mark-size) * 0.6);
    font-weight: 600;
    line-height: 1;
  }

  @media (forced-colors: active) {
    .letter {
      color: CanvasText;
    }
  }
</style>
