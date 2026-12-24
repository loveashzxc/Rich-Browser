<script lang="ts">
  import AddressField from "../components/AddressField.svelte";

  let {
    compact = false,
    sidebarVisible = true,
    bottomGap = true,
  }: { compact?: boolean; sidebarVisible?: boolean; bottomGap?: boolean } = $props();
</script>

<AddressField {compact} {sidebarVisible} {bottomGap}>
  {#snippet trailing(page)}
    <output data-trailing>{JSON.stringify(page)}</output>
  {/snippet}
</AddressField>
