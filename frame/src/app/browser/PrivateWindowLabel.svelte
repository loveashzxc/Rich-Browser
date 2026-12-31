<script lang="ts">
  import { IncognitoIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
</script>

<!-- Says what window this is for as long as it is open. Nothing to press: the
     window is moved by it, as by the band it stands in. -->
<div class="private-window" title={m.native_private_window()} data-tauri-drag-region>
  <Icon icon={IncognitoIcon} size={18} />
  <span>{m.native_private_window()}</span>
</div>

<style>
  .private-window {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    gap: 8px;
    box-sizing: border-box;
    min-inline-size: 32px;
    block-size: 28px;
    padding-inline: 11px 14px;
    border-radius: var(--radius-panel-field);
    background: var(--color-accent-soft);
    color: var(--color-text);
    font-size: 13px;
    font-weight: 600;
    white-space: nowrap;
    cursor: default;
  }

  .private-window > :global(*) {
    pointer-events: none;
  }

  .private-window > :global(svg) {
    flex: none;
    color: var(--color-accent);
  }

  /* The words stay for a screen reader and in the tooltip. */
  @media (width < 900px) {
    .private-window {
      padding-inline: 0;
      gap: 0;
    }

    span {
      position: absolute;
      overflow: hidden;
      clip-path: inset(50%);
      inline-size: 1px;
      block-size: 1px;
    }
  }
</style>
