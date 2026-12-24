<script lang="ts">
  import { PinIcon } from "@hugeicons/core-free-icons";
  import { extensions } from "$domain/extensions";
  import { tabs } from "$domain/tabs";
  import { webext } from "$domain/webext";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import ExtensionActionIcon from "./ExtensionActionIcon.svelte";
  import { holdWhilePopupOpen } from "../lib/popup-hold";
  import { openButtonMenu } from "../lib/button-menu";
  import { popupAnchor, toolbarItems, type ToolbarItem } from "../lib/toolbar";

  let { onchoose }: { onchoose?: () => void } = $props();
  let profileId = $derived(tabs.profile()?.id ?? null);
  let tabId = $derived(tabs.activeId());
  let items = $derived(toolbarItems(profileId, tabId));

  function invoke(event: MouseEvent, { install, action }: ToolbarItem) {
    const target = event.currentTarget;
    if (profileId === null || tabId === null || !action || !(target instanceof HTMLElement)) return;
    if (action.presents_popup) holdWhilePopupOpen();
    void extensions.invoke(profileId, tabId, action, popupAnchor(install, target));
    onchoose?.();
  }

  function openMenu(event: MouseEvent, { action }: ToolbarItem) {
    event.preventDefault();
    event.stopPropagation();
    const target = event.currentTarget;
    if (profileId === null || !action || !(target instanceof HTMLElement)) return;
    openButtonMenu(profileId, action, target.getBoundingClientRect());
  }
</script>

<!--
  The extensions as rows: the icon and its badge, the name, and whether it is
  pinned to the toolbar. At rail width they are rows of the column's native
  menu instead.
-->
<div class="actions" role="group" aria-label={m.webext_page_title()}>
  {#each items as item (item.install)}
    {@const pinned = item.installed?.pinned ?? false}
    {@const full = !pinned && webext.pinnedCount() >= webext.MAX_PINNED}
    <div class="row">
      <button
        type="button"
        aria-haspopup={item.action?.presents_popup ? "dialog" : undefined}
        title={item.name}
        disabled={!item.action?.enabled || extensions.isInvoking(item.install)}
        data-extension-install={item.install}
        class="item"
        onclick={(event) => invoke(event, item)}
        oncontextmenu={(event) => openMenu(event, item)}
      >
        <span class="glyph">
          <ExtensionActionIcon
            rgba={item.action?.icon_rgba_base64 ?? null}
            src={item.installed?.icon}
          />
          {#if item.action && item.action.badge.length > 0}
            <span aria-hidden="true" class="badge" data-unread={item.action.unread_badge}>
              {item.action.badge}
            </span>
          {/if}
        </span>
        <span class="name">{item.name}</span>
      </button>
      {#if item.installed}
        {@const id = item.installed.id}
        <button
          type="button"
          class="pin"
          aria-pressed={pinned}
          aria-label={m.webext_pin_named({ name: item.name })}
          title={full ? m.webext_pin_full() : pinned ? m.webext_unpin() : m.webext_pin()}
          disabled={full}
          onclick={() => void webext.setPinned(id, !pinned)}
        >
          <Icon icon={PinIcon} size={15} />
        </button>
      {/if}
    </div>
  {/each}
</div>

<style>
  .actions {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-block-size: 0;
    overflow-y: auto;
  }

  .actions:empty {
    display: none;
  }

  .row {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
    padding-inline-end: 5px;
    border-radius: var(--radius-control);
  }

  .row:has(.item:enabled:hover) {
    background: var(--color-fill-hover);
  }

  .item {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 12px;
    min-inline-size: 0;
    block-size: calc(var(--u) + 10px);
    padding-inline: 10px 6px;
    border: 0;
    border-radius: var(--radius-control);
    background: none;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
    cursor: default;
    outline: none;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .item:focus-visible {
    background: var(--color-fill-hover);
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .item:active {
    background: var(--row-pressed);
  }

  .item:disabled {
    opacity: 0.45;
  }

  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .pin {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: var(--u);
    block-size: var(--u);
    padding: 0;
    border: 0;
    border-radius: var(--radius-row);
    background: none;
    color: var(--color-muted);
    cursor: default;
    outline: none;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .pin:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .pin:disabled {
    opacity: 0.35;
  }

  .pin:hover:not(:disabled) {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .pin[aria-pressed="true"] {
    background: color-mix(in srgb, var(--color-accent) 16%, transparent);
    color: var(--color-accent-text);
  }

  .glyph {
    position: relative;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
  }

  .glyph :global(canvas) {
    width: 18px;
    height: 18px;
  }

  .badge {
    position: absolute;
    top: -5px;
    right: -8px;
    max-width: 30px;
    overflow: hidden;
    padding-inline: 4px;
    border-radius: var(--radius-capsule);
    background: var(--color-accent);
    box-shadow: 0 0 0 1.5px var(--color-menu);
    font-size: 9px;
    font-weight: 600;
    line-height: 14px;
    color: var(--color-on-accent);
    white-space: nowrap;
    text-overflow: ellipsis;
    pointer-events: none;
  }

  .badge[data-unread="true"] {
    background: var(--color-warning);
  }
</style>
