<script lang="ts">
  import { loadPasswordSettings } from "$features/settings";
  import { NativeVault, PasswordWorkspace, type VaultSession } from "$features/passwords";

  let { vault }: { vault?: VaultSession } = $props();
  const page = loadPasswordSettings();
</script>

{#snippet content(profile: string)}
  {#if !vault}
    <NativeVault {profile} />
  {:else if vault.scope && profile === vault.profile}
    {#key vault}
      <PasswordWorkspace session={vault} />
    {/key}
  {/if}
{/snippet}

{#await page then loaded}
  <loaded.default vault={content} />
{/await}
