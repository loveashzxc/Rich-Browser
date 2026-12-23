<script lang="ts">
  import { Dialog } from "bits-ui";
  import { deleteOldPasswords } from "$domain/site-data";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import SettingsRow from "$shared/ui/SettingsRow";

  let { profile, name }: { profile: string; name: string } = $props();

  let open = $state(false);
  let busy = $state(false);
  let result = $state<"deleted" | "failed" | null>(null);
  let opener: HTMLElement | null = null;

  function ask() {
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    if (!busy) result = null;
    open = true;
  }

  async function remove() {
    if (busy) return;
    busy = true;
    result = null;
    const deleted = await deleteOldPasswords(profile);
    busy = false;
    result = deleted ? "deleted" : "failed";
    if (deleted) open = false;
  }
</script>

<SettingsRow title={m.vault_old_title()} description={m.vault_old_help()}>
  <Button pending={busy} onclick={ask}>{m.vault_old_delete()}</Button>
</SettingsRow>
{#if result === "deleted"}
  <p role="status">{m.vault_old_deleted()}</p>
{:else if result === "failed" && !open}
  <p class="failed" role="alert">{m.vault_old_failed()}</p>
{/if}

<Dialog.Root bind:open>
  <Dialog.Portal>
    <Dialog.Overlay class="settings-dialog-overlay" />
    <Dialog.Content
      class="settings-dialog"
      onCloseAutoFocus={(event) => {
        if (opener?.isConnected) {
          event.preventDefault();
          opener.focus();
        }
      }}
    >
      <Dialog.Title class="settings-dialog-title">{m.vault_old_confirm()}</Dialog.Title>
      <Dialog.Description class="settings-dialog-description"
        >{m.vault_old_body({ profile: name })}</Dialog.Description
      >
      {#if result === "failed"}
        <p class="failed" role="alert">{m.vault_old_failed()}</p>
      {/if}
      <!-- Cancel comes first, so the dialog opens with the focus on it. -->
      <footer>
        <Button disabled={busy} onclick={() => (open = false)}>{m.action_cancel()}</Button>
        <Button variant="danger" pending={busy} onclick={() => void remove()}
          >{m.vault_old_apply()}</Button
        >
      </footer>
    </Dialog.Content>
  </Dialog.Portal>
</Dialog.Root>

<style>
  p {
    margin: 0;
    padding: 0 18px 14px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.5;
  }

  .failed {
    color: var(--color-danger);
  }

  :global(.settings-dialog) .failed {
    padding: 0;
  }
</style>
