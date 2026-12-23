<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { profiles } from "$domain/profiles";
  import * as m from "$shared/i18n/messages";
  import OldPasswords from "../OldPasswords.svelte";

  let { vault }: { vault?: Snippet<[profile: string]> } = $props();

  const profile = $derived(profiles.inPrivate() ? null : profiles.current());

  onMount(() => {
    void profiles.retain();
    return () => profiles.release();
  });
</script>

{#if profile}
  {#key profile.id}
    {@render vault?.(profile.id)}
    <OldPasswords profile={profile.id} name={profile.name} />
  {/key}
{:else}
  <p role="status">{m.settings_unavailable()}</p>
{/if}

<style>
  p {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }
</style>
