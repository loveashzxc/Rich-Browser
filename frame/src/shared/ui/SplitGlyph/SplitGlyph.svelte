<script lang="ts">
  /** Pages side by side, one of them filled. */
  let { count, current, size = 16 }: { count: number; current: number; size?: number } = $props();
  const width = $derived(19 / Math.max(1, count));
</script>

<svg
  aria-hidden="true"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="1.6"
>
  <rect
    x={2.5 + width * Math.max(0, current)}
    y="4"
    {width}
    height="16"
    rx="2.5"
    fill="currentColor"
    stroke="none"
    opacity="0.6"
  />
  <rect x="2.5" y="4" width="19" height="16" rx="3.5" />
  {#each Array.from({ length: Math.max(0, count - 1) }, (_, at) => at + 1) as at (at)}
    <path d="M{2.5 + width * at} 4v16" />
  {/each}
</svg>
