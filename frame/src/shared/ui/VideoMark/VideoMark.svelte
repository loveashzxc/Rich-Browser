<script lang="ts">
  // Drawn by few tabs and rarely, so that the start does not carry it.
  let { badge = false }: { badge?: boolean } = $props();
</script>

{#await import("./Mark.svelte") then mark}<mark.default {badge} />{/await}
