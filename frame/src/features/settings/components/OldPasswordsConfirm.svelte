<script lang="ts">
  import { deleteOldPasswords } from "$domain/site-data";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import AccountDialog from "./account/AccountDialog.svelte";

  let {
    open = $bindable(false),
    busy = $bindable(false),
    profile,
    name,
    ondeleted,
  }: {
    open?: boolean;
    busy?: boolean;
    profile: string;
    name: string;
    ondeleted: () => void;
  } = $props();

  let failed = $state(false);

  $effect(() => {
    if (open) failed = false;
  });

  async function remove() {
    if (busy) return;
    busy = true;
    failed = false;
    const deleted = await deleteOldPasswords(profile);
    busy = false;
    failed = !deleted;
    if (!deleted) return;
    open = false;
    ondeleted();
  }
</script>

<AccountDialog
  bind:open={() => open, (next) => (open = next || busy)}
  title={m.vault_old_confirm()}
  description={m.vault_old_body({ profile: name })}
>
  {#if failed}<p role="alert">{m.vault_old_failed()}</p>{/if}
  <!-- Cancel comes first, so the dialog opens with the focus on it. -->
  <footer>
    <Button disabled={busy} onclick={() => (open = false)}>{m.action_cancel()}</Button>
    <Button variant="danger" pending={busy} onclick={() => void remove()}
      >{m.vault_old_apply()}</Button
    >
  </footer>
</AccountDialog>

<style>
  p {
    margin: 0;
    color: var(--color-danger);
    font-size: var(--text-label);
    line-height: 1.5;
  }
</style>
