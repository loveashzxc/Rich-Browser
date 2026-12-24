<script lang="ts">
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import Key01Icon from "@hugeicons/core-free-icons/Key01Icon";
  import type { Snippet } from "svelte";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";

  /** The surface every saved-password card over a page shares. */
  let {
    label,
    heading,
    close,
    onclose,
    onkeydown,
    children,
  }: {
    label: string;
    heading: string;
    close: string;
    onclose: () => void;
    onkeydown?: (event: KeyboardEvent) => void;
    children: Snippet;
  } = $props();

  function pressed(event: KeyboardEvent) {
    if (
      event.isComposing ||
      event.defaultPrevented ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    )
      return;
    if (event.key !== "Escape") {
      onkeydown?.(event);
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    onclose();
  }
</script>

<div class="card" data-surface role="dialog" tabindex="-1" aria-label={label} onkeydown={pressed}>
  <header>
    <span class="mark" aria-hidden="true"><Icon icon={Key01Icon} size={18} /></span>
    <b>{heading}</b>
    <IconButton icon={Cancel01Icon} label={close} size={15} onclick={onclose} />
  </header>
  {@render children()}
</div>

<style>
  .card {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    inline-size: min(100%, 364px);
    padding: 16px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-menu);
    outline: none;
    background: var(--color-menu);
    box-shadow: var(--shadow-raised);
    transform-origin: right top;
    animation: unfold var(--motion-page) var(--ease-emphasized) backwards;
    color: var(--color-text);
    font-size: var(--text-body);
    line-height: 1.4;
  }

  header {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  header b {
    flex: 1;
    min-inline-size: 0;
    overflow-wrap: anywhere;
    font-weight: 650;
  }

  .mark {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 34px;
    block-size: 34px;
    border-radius: var(--radius-control);
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  @keyframes unfold {
    from {
      opacity: 0;
      transform: translateY(-5px) scale(0.97);
    }
  }
</style>
