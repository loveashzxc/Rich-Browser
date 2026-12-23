<script lang="ts">
  import ChromeMenu from "./ChromeMenu.svelte";
  import FieldMenu from "./FieldMenu.svelte";
  import PageMenu from "./PageMenu.svelte";
  import RowMenu from "./RowMenu.svelte";

  let { onsearchsettings }: { onsearchsettings: () => void } = $props();
</script>

<!-- Each gives up for itself: one that cannot draw leaves the others be. -->
<PageMenu />
<ChromeMenu />
<RowMenu />
<FieldMenu {onsearchsettings} />
