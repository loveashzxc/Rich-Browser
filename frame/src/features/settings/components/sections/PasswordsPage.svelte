<script lang="ts">
  import { onMount } from "svelte";
  import { profiles } from "$domain/profiles";
  import * as m from "$shared/i18n/messages";
  import { commands, type PasswordPreferenceV1, type PasswordChangeV1 } from "$shared/ipc/bindings";
  import { observe } from "$shared/lib/observe";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Select from "$shared/ui/Select";
  import Button from "$shared/ui/Button";
  import OldPasswords from "../OldPasswords.svelte";

  import type { Snippet } from "svelte";

  let { vault }: { vault?: Snippet<[profile: string]> } = $props();

  const options = [
    { value: "webview2", label: "WebView2" },
    { value: "rich", label: "Rich Browser" },
  ];
  const profile = $derived(profiles.inPrivate() ? null : profiles.current());
  let preference = $state.raw<PasswordPreferenceV1 | null>(null);
  let busy = $state(false);
  let generation = 0;

  onMount(() => {
    void profiles.retain();
    return () => profiles.release();
  });

  $effect(() => {
    const id = profile?.id;
    preference = null;
    busy = false;
    if (id) void request(id, null);
    return () => {
      generation++;
    };
  });

  async function request(id: string, change: PasswordChangeV1 | null) {
    const ticket = ++generation;
    busy = true;
    const result = await observe(
      Promise.resolve().then(() => commands.passwordManagerPreference(id, change)),
      5000,
    );
    if (ticket !== generation || profile?.id !== id) return;
    busy = false;
    preference =
      result.state === "received" && result.value?.status === "ok" ? result.value.data : null;
  }

  function choose(next: string) {
    if (
      !profile ||
      !preference ||
      busy ||
      (next !== "rich" && next !== "webview2") ||
      next === preference.saved
    )
      return;
    void request(profile.id, { expected: preference.saved, next });
  }
</script>

<SettingsGroup title={m.password_manager_label()} description={m.password_manager_legacy()}>
  <SettingsRow
    title={profile?.name ?? m.settings_current_profile()}
    description={m.password_manager_help()}
  >
    {#if busy}
      <span role="status">{m.surface_loading()}</span>
    {:else if profile && preference}
      <Select
        label={m.password_manager_label()}
        labelHidden
        {options}
        value={preference.saved}
        onchange={choose}
      />
    {:else if profile}
      <Button
        onclick={() => {
          if (profile) void request(profile.id, null);
        }}>{m.panel_retry()}</Button
      >
    {:else}
      <span role="status">{m.settings_unavailable()}</span>
    {/if}
  </SettingsRow>
  {#if !busy && profile && preference?.at_launch === "rich"}
    {#key profile.id}
      <OldPasswords profile={profile.id} name={profile.name} />
    {/key}
  {/if}
  {#if !busy && profile && !preference}
    <p role="alert">{m.settings_protection_change_failed()}</p>
  {:else if preference?.restart_required}
    <p role="status">
      <strong>{m.update_restart_title()}</strong>
      {m.password_manager_restart({
        manager: preference.saved === "rich" ? "Rich Browser" : "WebView2",
      })}
    </p>
  {/if}
</SettingsGroup>

{#if !busy && profile && preference?.at_launch === "rich"}
  {#key profile.id}
    {#if vault}
      {@render vault(profile.id)}
    {/if}
  {/key}
{/if}

<style>
  p {
    margin: 0;
    padding: 0 18px 14px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.5;
    overflow-wrap: anywhere;
  }

  strong {
    color: var(--color-text);
  }
</style>
