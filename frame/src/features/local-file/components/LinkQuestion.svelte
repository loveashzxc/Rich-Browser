<script lang="ts">
  import { onMount } from "svelte";
  import type { LocalFileLink } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";

  // The page chose where the press that opened this would land.
  const SETTLE_MS = 500;

  let { link, onanswer }: { link: LocalFileLink; onanswer: (open: boolean) => void } = $props();
  let cancel = $state<HTMLButtonElement>();
  const shownAt = performance.now();
  onMount(() => queueMicrotask(() => cancel?.focus()));
</script>

<p class="site" dir="ltr">{link.site}</p>
<!-- A long address scrolls by keyboard. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<p class="address" dir="ltr" tabindex="0">{link.address}</p>
<footer>
  <Button bind:ref={cancel} onclick={() => onanswer(false)}>{m.action_cancel()}</Button>
  <Button
    onclick={() => {
      if (performance.now() - shownAt >= SETTLE_MS) onanswer(true);
    }}>{m.document_link_open()}</Button
  >
</footer>

<style>
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .site {
    font-size: 20px;
    font-weight: 550;
    line-height: 1.3;
  }

  .address {
    max-block-size: 160px;
    margin-block-start: 10px;
    padding: 10px 12px;
    overflow-y: auto;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: var(--color-label-secondary);
    font-size: var(--text-label);
    line-height: 1.5;
    user-select: text;
  }

  .address:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }
</style>
