<script lang="ts">
  import { extensions } from "$domain/extensions";
  import { tabs } from "$domain/tabs";
  import { webext } from "$domain/webext";
  import * as m from "$shared/i18n/messages";
  import ExtensionActionIcon from "./ExtensionActionIcon.svelte";
  import { holdWhilePopupOpen } from "../lib/popup-hold";
  import { openButtonMenu } from "../lib/button-menu";
  import { popupAnchor, toolbarItems, type ToolbarItem } from "../lib/toolbar";

  let profileId = $derived(tabs.profile()?.id ?? null);
  let tabId = $derived(tabs.activeId());
  let pinned = $derived(
    toolbarItems(profileId, tabId)
      .filter((item) => item.installed?.pinned)
      .slice(0, webext.MAX_PINNED),
  );
  let shortcut = $derived(extensions.actionShortcut(profileId, tabId));
  // As many whole buttons as the row leaves them; the rest stay in the panel.
  let room = $state(0);
  let size = $state(0);
  let shown = $derived(
    size > 0 ? pinned.slice(0, Math.max(0, Math.floor((room - 5) / (size + 4)))) : pinned,
  );

  function invoke(event: MouseEvent, { action }: ToolbarItem) {
    const target = event.currentTarget;
    if (profileId === null || tabId === null || !action || !(target instanceof HTMLElement)) return;
    if (action.presents_popup) holdWhilePopupOpen();
    void extensions.invoke(profileId, tabId, action, target.getBoundingClientRect());
  }

  function openMenu(event: MouseEvent, { action }: ToolbarItem) {
    event.preventDefault();
    const target = event.currentTarget;
    if (profileId === null || !action || !(target instanceof HTMLElement)) return;
    openButtonMenu(profileId, action, target.getBoundingClientRect());
  }

  // An extension's key opens its action whatever the toolbar shows.
  $effect(() => {
    const request = shortcut;
    if (request === null || profileId === null || tabId === null) return;
    const action = extensions
      .activeActions(profileId, tabId)
      .find(
        (candidate) =>
          candidate.runtime.install_id === request.runtime.install_id &&
          candidate.runtime.generation === request.runtime.generation &&
          candidate.revision === request.action_revision,
      );
    if (!action?.enabled || extensions.isInvoking(action.runtime.install_id)) return;
    if (!extensions.consumeActionShortcut(request.projection_revision)) return;
    const anchor = popupAnchor(action.runtime.install_id, document.body);
    void extensions.invoke(profileId, tabId, action, anchor);
  });
</script>

<!--
  Pinned extensions keep their buttons left of the toolbar's own, one press
  from their popup. It stays mounted when nothing is pinned: the extensions'
  keys are answered here.
-->
{#if pinned.length > 0}
  <div
    class="pins"
    role="group"
    aria-label={m.webext_page_title()}
    style:--count={pinned.length}
    bind:clientWidth={room}
    bind:clientHeight={size}
  >
    {#each shown as item (item.install)}
      <button
        type="button"
        class="pin"
        title={item.name}
        aria-label={item.name}
        aria-haspopup={item.action?.presents_popup ? "dialog" : undefined}
        disabled={!item.action?.enabled || extensions.isInvoking(item.install)}
        data-pinned-extension={item.install}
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
      </button>
    {/each}
    {#if shown.length > 0}<span class="rule" aria-hidden="true"></span>{/if}
  </div>
{/if}

<style>
  /* Its width is what its buttons ask for, and it gives way before the
     address does. */
  .pins {
    display: flex;
    flex: 0 1000 calc(var(--count) * (var(--u) + 4px) + 5px);
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
    min-inline-size: 0;
    block-size: var(--u);
    overflow: hidden;
  }

  .rule {
    flex: none;
    inline-size: 1px;
    block-size: 16px;
    margin-inline-end: 4px;
    background: var(--color-border);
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
    cursor: default;
    outline: none;
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  .pin:hover,
  .pin:focus-visible {
    background: var(--color-fill-hover);
  }

  .pin:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .pin:active {
    background: var(--row-pressed);
  }

  .pin:disabled {
    opacity: 0.45;
  }

  .glyph {
    position: relative;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
  }

  .badge {
    position: absolute;
    top: -5px;
    right: -8px;
    max-width: 26px;
    overflow: hidden;
    padding-inline: 3px;
    border-radius: var(--radius-capsule);
    background: var(--color-accent);
    font-size: 9px;
    font-weight: 600;
    line-height: 13px;
    color: var(--color-on-accent);
    white-space: nowrap;
    text-overflow: ellipsis;
    pointer-events: none;
  }

  .badge[data-unread="true"] {
    background: var(--color-warning);
  }
</style>
