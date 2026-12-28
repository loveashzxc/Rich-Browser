<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type ReleaseAction, type ReleaseView } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Button from "$shared/ui/Button";
  import Switch from "$shared/ui/Switch";

  let view = $state.raw<ReleaseView | null>(null);
  let asked = $state(false);
  let busy = $state(false);
  let failed = $state(false);
  let revision = 0;

  async function send(action: ReleaseAction) {
    const start = revision;
    busy = true;
    if (action === "check") asked = true;
    try {
      const result = await commands.releaseUpdate(action);
      if (start === revision && result) view = result;
      failed = !result && action !== "status";
    } catch {
      failed = true;
    } finally {
      busy = false;
    }
  }
  onMount(() => {
    const update = (e: Event) => {
      const next = (e as CustomEvent<ReleaseView | null>).detail;
      if (next) {
        revision++;
        view = next;
      }
    };
    window.addEventListener("rich:release", update);
    void send("status");
    return () => window.removeEventListener("rich:release", update);
  });
</script>

{#if view}
  <SettingsRow title={m.pref_updates_auto()} description={m.release_privacy()}>
    <Switch
      label={m.pref_updates_auto()}
      labelHidden
      checked={view.automatic}
      disabled={busy}
      onchange={(value) => void send(value ? "enable" : "disable")}
    />
  </SettingsRow>
  <SettingsRow
    title={m.settings_check_updates()}
    description={failed || view.phase === "failed"
      ? m.release_failed()
      : view.version
        ? m.release_available({ version: view.version })
        : asked && view.phase === "idle"
          ? m.release_current()
          : undefined}
  >
    <Button
      size="compact"
      pending={busy || view.phase === "checking"}
      onclick={() => void send(view?.version && view.phase !== "failed" ? "show" : "check")}
    >
      {view.version && view.phase !== "failed"
        ? m.release_menu({ version: view.version })
        : m.release_check()}
    </Button>
  </SettingsRow>
{/if}
