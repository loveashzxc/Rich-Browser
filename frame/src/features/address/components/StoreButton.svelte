<script lang="ts">
  import { Delete02Icon, Download01Icon } from "@hugeicons/core-free-icons";
  import { tabs } from "$domain/tabs";
  import { holdChromeModal } from "$domain/surface";
  import { webext } from "$domain/webext";
  import Button from "$shared/ui/Button";
  import ChromeDialog from "$shared/ui/ChromeDialog";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";

  let { listedId, narrow }: { listedId: string; narrow: boolean } = $props();

  let installed = $derived(webext.named(listedId));
  let removing = $state(false);
  $effect(() => {
    void listedId;
    removing = false;
  });
  // The store's own page asks for a removal; the browser still confirms it.
  $effect(() => {
    if (installed === null || !webext.isRemovalAsked(installed.id)) return;
    removing = true;
    webext.settleRemovalAsk();
  });
  let failure = $derived(webext.review() === null ? webext.error() : null);
  let busy = $derived(webext.isInstalling());
</script>

<!--
  One line, inside the address field: the page lies right under the band, so
  anything that hangs below the field is hidden by it. Questions and failures
  open as dialogs, which take the page off the screen.
-->
{#if installed}
  {#if narrow}
    <IconButton
      icon={Delete02Icon}
      label={m.webext_store_remove()}
      size={14}
      buttonSize={24}
      onclick={() => (removing = true)}
    />
  {:else}
    <Button variant="secondary" size="compact" onclick={() => (removing = true)}
      >{m.webext_store_remove()}</Button
    >
  {/if}
{:else if narrow}
  <IconButton
    icon={Download01Icon}
    label={busy ? m.webext_store_installing() : m.webext_store_install()}
    size={14}
    buttonSize={24}
    disabled={busy}
    onclick={() => {
      const id = tabs.activeId();
      if (id !== null) void webext.prepare(id);
    }}
  />
{:else}
  <Button
    variant="primary"
    size="compact"
    pending={busy}
    data-extension-store-install
    onclick={() => {
      const id = tabs.activeId();
      if (id !== null) void webext.prepare(id);
    }}>{busy ? m.webext_store_installing() : m.webext_store_install()}</Button
  >
{/if}

<ChromeDialog
  hold={holdChromeModal}
  bind:open={() => removing && installed !== null, (open) => (removing = open)}
  title={installed ? m.webext_remove_confirm({ name: installed.name }) : ""}
  width={420}
>
  <footer>
    <Button variant="secondary" onclick={() => (removing = false)}>{m.webext_keep()}</Button>
    <Button
      variant="danger"
      onclick={() => {
        removing = false;
        if (installed) void webext.uninstall(installed.id);
      }}>{m.webext_remove()}</Button
    >
  </footer>
</ChromeDialog>

<ChromeDialog
  hold={holdChromeModal}
  bind:open={() => failure !== null, (open) => !open && webext.dismissError()}
  title={m.webext_store_install()}
  width={420}
>
  <p role="alert">{failure}</p>
  <footer>
    <Button variant="secondary" onclick={() => webext.dismissError()}>{m.image_text_close()}</Button
    >
  </footer>
</ChromeDialog>
