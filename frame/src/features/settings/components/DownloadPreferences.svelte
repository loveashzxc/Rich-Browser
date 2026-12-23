<script lang="ts">
  import { untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { tabs } from "$domain/tabs";
  import { DownloadSession, displayDirectory } from "$domain/downloads";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Button from "$shared/ui/Button";
  import Switch from "$shared/ui/Switch";
  import { IS_WINDOWS } from "$shared/platform";
  let profile = $derived(tabs.profile()?.id ?? "unbound");
  let session = $state.raw(untrack(() => new DownloadSession(profile)));
  $effect(() => {
    const next = new DownloadSession(profile);
    session = next;
    void next.perform({ kind: "preferences" });
    return () => next.stop();
  });
</script>

<SettingsGroup
  title={m.section_downloads()}
  description={session.error === "unsupported"
    ? m.download_error_unsupported()
    : session.error
      ? m.download_error_unavailable()
      : undefined}
>
  <SettingsRow
    settingId="downloads.path"
    title={m.pref_downloads_path()}
    description={session.preferences?.directory
      ? displayDirectory(session.preferences.directory)
      : session.preferences || session.error
        ? m.download_default_directory()
        : m.download_settings_loading()}
  >
    <Button
      disabled={session.busy || !session.preferences || !session.supported}
      onclick={() => void session.perform({ kind: "choose_directory" })}
      >{m.settings_choose_folder()}</Button
    >
  </SettingsRow>
  <SettingsRow
    settingId="downloads.ask"
    title={m.pref_downloads_ask()}
    description={m.pref_downloads_ask_help()}
  >
    {#key session.preferences}
      <Switch
        label={m.pref_downloads_ask()}
        labelHidden
        checked={session.preferences?.ask_destination ?? false}
        disabled={session.busy || !session.preferences || !session.supported}
        onchange={(enabled) => void session.perform({ kind: "set_ask_destination", enabled })}
      />
    {/key}
  </SettingsRow>
  {#if IS_WINDOWS}
    <SettingsRow
      settingId="downloads.sort"
      title={m.pref_downloads_sort()}
      description={m.pref_downloads_sort_help()}
    >
      {#key session.preferences}
        <Switch
          label={m.pref_downloads_sort()}
          labelHidden
          checked={session.preferences?.sort_into_folders ?? false}
          disabled={session.busy || !session.preferences || !session.supported}
          onchange={(enabled) => void session.perform({ kind: "set_sort_into_folders", enabled })}
        />
      {/key}
    </SettingsRow>
  {/if}
  <SettingsRow
    settingId="downloads.warn"
    title={m.pref_downloads_warn()}
    description={m.pref_downloads_warn_help()}
  >
    {#key session.preferences}
      <Switch
        label={m.pref_downloads_warn()}
        labelHidden
        checked={session.preferences?.warn_dangerous_types ?? true}
        disabled={session.busy || !session.preferences || !session.supported}
        onchange={(enabled) => void session.perform({ kind: "set_warn_dangerous_types", enabled })}
      />
    {/key}
  </SettingsRow>
</SettingsGroup>
