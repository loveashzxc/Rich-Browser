<script lang="ts">
  import Studio from "./Studio.svelte";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import { Cancel01Icon, PaintBoardIcon } from "@hugeicons/core-free-icons";
  let { onclose }: { onclose: () => void } = $props();
</script>

<div class="studio-panel">
  <header>
    <Icon icon={PaintBoardIcon} size={19} /><strong>{m.section_appearance()}</strong><button
      type="button"
      aria-label={m.tool_close()}
      onclick={onclose}><Icon icon={Cancel01Icon} size={16} /></button
    >
  </header>
  <Studio panel />
</div>

<style>
  .studio-panel {
    padding: 9px 14px 14px;
    max-height: inherit;
    overflow: auto;
    scrollbar-width: thin;
  }

  header {
    display: flex;
    gap: 11px;
    align-items: center;
    color: var(--color-accent-text);
    margin: 0 0 10px;
  }

  strong {
    font-size: 15px;
    letter-spacing: -0.035em;
    font-weight: 600;
    flex: 1;
    color: var(--color-text);
  }

  button {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: var(--radius-control);
    color: var(--color-text);
  }

  button:hover {
    background: var(--color-fill-hover);
  }
</style>
