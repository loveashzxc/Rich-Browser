<!-- On the profile circle: the copies are kept, or one did not get through. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { account } from "$domain/account";

  onMount(() => {
    void account.watch();
  });

  const view = $derived(account.current());
</script>

{#if view?.on}<span
    class="account-dot"
    data-warn={view.trouble !== null || view.restart_held}
    aria-hidden="true"
  ></span>{/if}

<style>
  .account-dot {
    position: absolute;
    inset-inline-end: 0;
    inset-block-end: 0;
    width: 8px;
    height: 8px;
    border: 2px solid var(--color-surface);
    border-radius: 50%;
    background: var(--color-success);
  }

  .account-dot[data-warn="true"] {
    background: var(--color-warning);
  }
</style>
