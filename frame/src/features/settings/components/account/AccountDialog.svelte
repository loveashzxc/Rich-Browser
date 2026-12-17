<script lang="ts">
  import type { Snippet } from "svelte";
  import { holdChromeModal } from "$domain/surface";
  import ChromeDialog from "$shared/ui/ChromeDialog";

  let {
    open = $bindable(false),
    ...content
  }: {
    open?: boolean;
    title: string;
    description?: string;
    width?: number;
    children: Snippet;
  } = $props();
</script>

<ChromeDialog bind:open hold={holdChromeModal} {...content} />
