<!-- What came back. The browser shows it after a restart. -->
<script lang="ts">
  import { account } from "$domain/account";
  import { commands, type AccountReply } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";

  let { restored }: { restored: Extract<AccountReply, { kind: "restored" }> } = $props();

  let listed = $state(false);
  const counts = $derived(restored.counts);
  /** The restart did not happen, so tabs are not being saved. */
  const held = $derived(account.current()?.restart_held ?? false);
</script>

{#if restored.partial}<p class="partly" role="alert">{m.account_partly()}</p>{/if}
<ul>
  {#if counts.passwords}<li>
      <b>{m.account_ready_passwords({ count: counts.passwords })}</b>
      <small>{m.account_ready_passwords_help()}</small>
    </li>{/if}
  {#if counts.tabs || counts.spaces}<li>
      <b>{m.account_ready_tabs({ tabs: counts.tabs, spaces: counts.spaces })}</b>
      <small>{m.account_ready_tabs_help()}</small>
    </li>{/if}
  {#if counts.bookmarks}<li>
      <b>{m.account_ready_bookmarks({ count: counts.bookmarks })}</b>
    </li>{/if}
  {#if counts.notes}<li><b>{m.account_ready_notes({ count: counts.notes })}</b></li>{/if}
  {#if counts.extensions}<li>
      <b>{m.account_ready_extensions({ count: counts.extensions })}</b>
      <small>{m.account_ready_extensions_help()}</small>
      {#if listed}<small>{restored.extensions.map((extension) => extension.name).join(", ")}</small
        >{:else}<Button size="compact" onclick={() => (listed = true)}
          >{m.account_view_list()}</Button
        >{/if}
    </li>{/if}
</ul>
{#if !restored.partial}<p>{m.account_ready_sites()}</p>{/if}
{#if held}<p class="partly" role="alert">{m.account_restart_held()}</p>
{:else}<p role="status">{m.account_restarting()}</p>{/if}
<footer>
  <Button variant="primary" onclick={() => void commands.appRelaunch()}>
    {held ? m.account_restart() : m.account_open_browser()}
  </Button>
</footer>

<style>
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    justify-items: start;
    gap: 3px;
    padding: 10px 0;
    border-bottom: 1px solid var(--color-border);
  }

  li:last-child {
    border-bottom: 0;
  }

  b {
    font-size: var(--text-body);
    font-weight: 550;
  }

  small,
  p {
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.5;
  }

  .partly {
    color: var(--color-text);
  }

  footer {
    display: flex;
    margin-block-start: 8px;
  }
</style>
