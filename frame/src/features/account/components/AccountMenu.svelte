<!-- The Rich account inside the menu of the profile circle. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { account } from "$domain/account";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import { when } from "../lib/format";

  let { onopen }: { onopen: (event: MouseEvent) => void } = $props();

  onMount(() => {
    void account.watch();
  });

  const view = $derived(account.current());

  function google(event: MouseEvent) {
    onopen(event);
    void account.signIn({ external: false, back: true });
  }
</script>

{#if view?.available || view?.on}
  <section aria-label={m.account_name()}>
    <b>{m.account_name()}</b>
    {#if !view.on}
      <small>{m.account_menu_off()}</small>
      <div>
        <Button size="compact" variant="primary" onclick={google}>{m.account_sign_in()}</Button>
      </div>
    {:else}
      <small role="status">
        {#if view.restart_held}{m.account_restart_needed()}
        {:else if view.saving}{m.account_saving()}
        {:else if view.trouble}{m.account_menu_not_updated()}
        {:else if view.last_taken}{m.account_saved()} · {when(view.last_taken)}
        {:else}{m.account_not_yet()}{/if}
      </small>
      <div>
        <Button size="compact" onclick={onopen}>{m.account_title()}</Button>
        <Button
          size="compact"
          pending={view.saving}
          onclick={() => void account.call({ kind: "save" })}>{m.account_save_now()}</Button
        >
      </div>
    {/if}
  </section>
{/if}

<style>
  section {
    display: grid;
    gap: 6px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--color-border);
    text-align: start;
  }

  b {
    font-size: var(--text-body);
    font-weight: 550;
  }

  small {
    max-width: 30ch;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.45;
  }

  div {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
</style>
