<script lang="ts">
  import { extensions } from "$domain/extensions";
  import { surface as browserPage } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { webext } from "$domain/webext";
  import { commands } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import ExtensionActions from "./ExtensionActions.svelte";

  let { onchoose }: { onchoose?: () => void } = $props();
  let failure = $derived(extensions.failureReason(tabs.profile()?.id ?? null, tabs.activeId()));
  let installed = $derived(webext.list().length > 0);

  const failureMessage = (reason: ReturnType<typeof extensions.failureReason>) => {
    switch (reason) {
      case "tab_discarded":
        return m.webext_action_failed_sleeping();
      case "action_disabled":
        return m.webext_action_failed_disabled();
      case "popup_capacity_exceeded":
      case "capacity_exceeded":
        return m.webext_action_failed_capacity();
      case "unsupported_platform":
        return m.webext_action_failed_platform();
      case "shutting_down":
        return m.webext_action_failed_closing();
      case "runtime_superseded":
      case "runtime_unavailable":
      case "tab_unavailable":
      case "action_unavailable":
        return m.webext_action_failed_changed();
      case "popup_unavailable":
        return m.webext_action_failed_popup();
      case "invalid_request":
      case "native_admission_failed":
        return m.webext_action_failed_refused();
      case null:
        return "";
    }
  };

  function manage() {
    void browserPage.open("extensions");
    onchoose?.();
  }

  function find() {
    void commands.browserOpenUrl("https://chromewebstore.google.com/", true);
    onchoose?.();
  }
</script>

<!-- A row for each extension, then the way to manage them and to find more. -->
{#if webext.isAvailable()}
  <div class="extensions">
    {#if !installed}<p class="empty">{m.webext_empty_title()}</p>{/if}
    <ExtensionActions {onchoose} />
    {#if failure !== null}
      <p role="status" aria-live="polite" class="failure">{failureMessage(failure)}</p>
    {/if}
    <div class="foot">
      {#if installed}<button
          type="button"
          class="act"
          aria-label={m.webext_manage()}
          onclick={manage}>{m.webext_manage_short()}</button
        >{/if}
      <button type="button" class="act" onclick={find}>{m.webext_find_new()}</button>
    </div>
  </div>
{/if}

<style>
  .extensions {
    display: flex;
    flex-direction: column;
    min-block-size: 0;
  }

  .empty,
  .failure {
    margin: 0;
    padding: 6px 10px;
    font-size: var(--text-label);
    line-height: 1.4;
    color: var(--color-muted);
  }

  .foot {
    display: flex;
    flex: none;
    gap: 6px;
    padding-block-start: 8px;
  }

  .act {
    flex: 1;
    min-block-size: calc(var(--u) + 2px);
    padding-inline: 12px;
    border: 0;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: var(--color-text);
    cursor: default;
    font: inherit;
    font-size: var(--text-body);
    font-weight: 500;
    outline: none;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .act:hover {
    background: var(--color-fill-hover);
  }

  .act:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }
</style>
