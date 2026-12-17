<script lang="ts">
  import { untrack } from "svelte";
  import { tabs } from "$domain/tabs";
  import { holdChromeModal } from "$domain/surface";
  import ChromeDialog from "$shared/ui/ChromeDialog";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Field from "$shared/ui/Field";

  let { id, ondismiss }: { id: string | null; ondismiss: () => void } = $props();
  const tab = $derived(tabs.tabs().find((tab) => tab.id === id && !!tab.url));
  let draft = $state("");
  let pending = $state(false);
  let failed = $state(false);

  $effect.pre(() => {
    if (id === null) return;
    untrack(() => {
      draft = tab?.custom_title ?? tab?.title ?? "";
      failed = false;
    });
  });
  $effect(() => {
    if (id !== null && !tab) ondismiss();
  });

  async function save(title: string | null) {
    const target = id;
    if (!target || !tab || pending) return;
    pending = true;
    failed = false;
    try {
      const result = await tabs.renameTab(target, title);
      if (id !== target) return;
      if (result.outcome === "applied" || result.outcome === "no_op") ondismiss();
      else failed = true;
    } finally {
      pending = false;
    }
  }
</script>

<ChromeDialog
  hold={holdChromeModal}
  bind:open={
    () => id !== null && !!tab,
    (open) => {
      if (!open && !pending) ondismiss();
    }
  }
  title={m.tab_custom_name()}
  width={420}
>
  <form
    onsubmit={(event) => {
      event.preventDefault();
      void save(draft.trim() || null);
    }}
  >
    <Field
      label={m.space_name()}
      bind:value={draft}
      maxlength={160}
      placeholder={tab?.title}
      disabled={pending}
      error={failed ? m.settings_save_error() : undefined}
    />
    <footer>
      {#if tab?.custom_title}
        <Button type="button" disabled={pending} onclick={() => void save(null)}
          >{m.folio_reset()}</Button
        >
      {/if}
      <Button type="button" disabled={pending} onclick={ondismiss}>{m.action_cancel()}</Button>
      <Button type="submit" variant="primary" {pending}>{m.space_save()}</Button>
    </footer>
  </form>
</ChromeDialog>

<style>
  form {
    margin-block-start: 16px;
  }
</style>
