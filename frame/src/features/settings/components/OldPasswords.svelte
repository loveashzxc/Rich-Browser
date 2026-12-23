<script lang="ts">
  import { onMount } from "svelte";
  import { oldPasswords } from "$domain/site-data";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import OldPasswordsConfirm from "./OldPasswordsConfirm.svelte";

  let { profile, name }: { profile: string; name: string } = $props();

  let logins = $state<"unknown" | "none" | "left" | "deleted">("unknown");
  let open = $state(false);
  let busy = $state(false);

  onMount(() => {
    // Without an answer the offer stays: deleting nothing does no harm.
    void oldPasswords(profile).then((known) => (logins = known === "none" ? "none" : "left"));
  });
</script>

{#if logins === "left" || logins === "deleted"}
  <SettingsGroup title={m.vault_old_title()}>
    {#if logins === "left"}
      <SettingsRow title={m.vault_old_help()}>
        <Button pending={busy} onclick={() => (open = true)}>{m.vault_old_delete()}</Button>
      </SettingsRow>
    {:else}
      <p role="status">{m.vault_old_deleted()}</p>
    {/if}
  </SettingsGroup>
{/if}
<OldPasswordsConfirm bind:open bind:busy {profile} {name} ondeleted={() => (logins = "deleted")} />

<style>
  p {
    margin: 0;
    padding: 14px 18px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.5;
  }
</style>
