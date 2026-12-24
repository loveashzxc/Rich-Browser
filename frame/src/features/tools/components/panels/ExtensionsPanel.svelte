<script lang="ts">
  import { PuzzleIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { webext } from "$domain/webext";
  import { untrack } from "svelte";
  import { ExtensionsSection } from "$features/extensions";
  import PanelFrame from "./PanelFrame.svelte";

  let { onclose, onchoose }: { onclose: () => void; onchoose?: () => void } = $props();

  $effect(() => {
    if (!untrack(() => webext.isAvailable()) && webext.list().length === 0) {
      void webext.refresh();
    }
  });
</script>

<PanelFrame icon={PuzzleIcon} title={m.section_extensions()} {onclose}>
  {#if !webext.isAvailable()}<p class="folio-empty">{m.webext_empty_title()}</p>{/if}
  <ExtensionsSection {onchoose} />
</PanelFrame>
