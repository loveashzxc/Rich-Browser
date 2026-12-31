<script lang="ts">
  let {
    width = 16,
  }: {
    /** Of the whole screen; its height follows. */
    width?: number;
  } = $props();
</script>

<!-- A screen with a small one filled in its corner. -->
<svg {width} height={(width * 13) / 16} viewBox="0 0 16 13" aria-hidden="true">
  <rect x="0.8" y="0.8" width="14.4" height="11.4" rx="2.6" />
  <rect class="small" x="8" y="6.2" width="5" height="3.8" rx="0.9" />
</svg>

<style>
  svg {
    display: block;
    flex: none;
    fill: none;
    stroke: currentcolor;
    stroke-width: 1.6;
  }

  .small {
    fill: currentcolor;
    stroke: none;
  }
</style>
