<script lang="ts">
  import { onMount } from "svelte";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import { tabs } from "$domain/tabs";
  import type { PreviewHole } from "$domain/layout";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";

  // The page itself is native and sits in the hole under this header. Only the
  // backdrop around it and the header are chrome's to draw.
  let { look }: { look: PreviewHole } = $props();

  let dialog = $state<HTMLDivElement>();

  const close = () => tabs.close(look.tab);
  // Switching to the tab keeps the same live page; nothing is loaded again.
  const keep = () => tabs.activate(look.tab);

  onMount(() => {
    const back = document.activeElement;
    dialog?.focus();
    return () => {
      if (back instanceof HTMLElement) back.focus();
    };
  });
</script>

{#if look.backdrop}
  <!-- The page under the look: a picture, so nothing in it can be touched. -->
  <div
    class="page"
    style:left="{look.page.x}px"
    style:top="{look.page.y}px"
    style:width="{look.page.width}px"
    style:height="{look.page.height}px"
  >
    <img src={look.backdrop} alt="" />
  </div>
{/if}
<div class="backdrop" role="presentation" onclick={close}></div>
<div
  bind:this={dialog}
  class="head"
  style:left="{look.x}px"
  style:top="{look.y - 44}px"
  style:width="{look.width}px"
  role="dialog"
  aria-label={m.preview_title()}
  tabindex="-1"
  onkeydown={(event) => {
    // The browser's own keys act on the page hidden under the look.
    if (event.ctrlKey || event.metaKey || event.altKey) event.stopPropagation();
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    close();
  }}
>
  <p class="address" title={look.url}>{look.url}</p>
  <Button size="compact" variant="primary" onclick={keep}>{m.preview_open_tab()}</Button>
  <button type="button" class="close" aria-label={m.preview_close()} onclick={close}>
    <Icon icon={Cancel01Icon} size={16} />
  </button>
</div>

<style>
  .page {
    position: fixed;
    z-index: 29;
    overflow: hidden;
    border-radius: var(--radius-row);
    pointer-events: none;
  }

  /* The picture is small: blurred on purpose, and grown past the edges so they
     do not fade. */
  .page img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    object-position: top left;
    filter: blur(6px);
    transform: scale(1.04);
  }

  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 30;
    background: color-mix(in srgb, black 42%, transparent);
  }

  .head {
    position: fixed;
    z-index: 31;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 44px;
    padding-inline: 12px 8px;
    border-radius: var(--radius-row) var(--radius-row) 0 0;
    background: var(--color-raised);
    color: var(--color-text);
    box-shadow: var(--shadow-float);
    outline: none;
  }

  .address {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    color: var(--color-muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .close {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: var(--radius-row);
    background: transparent;
    color: inherit;
  }

  .close:hover {
    background: var(--color-fill);
  }

  .close:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: -2px;
  }
</style>
