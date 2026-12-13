<script lang="ts">
  import { FlashIcon, Tick02Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { preferences } from "$domain/preferences";
  import Icon from "$shared/ui/Icon";
  import PanelFrame from "./PanelFrame.svelte";
  import { CUSTOM_DEFAULT, PANEL_MODES } from "$shared/lib/performance-modes";

  let { onclose }: { onclose: () => void } = $props();
  let current = $derived(preferences.value("performance.memory"));

  function choose(value: string, after: string) {
    if (value === "custom") void preferences.setPerformanceMode("custom", after, CUSTOM_DEFAULT);
    else void preferences.setPerformanceMode(value, after);
  }
</script>

<PanelFrame icon={FlashIcon} title={m.section_performance()} {onclose}>
  {#each PANEL_MODES as mode (mode.value)}
    <button
      type="button"
      class="folio-row"
      class:on={mode.value === current}
      aria-checked={mode.value === current}
      role="menuitemradio"
      onclick={() => choose(mode.value, mode.after)}
    >
      <span>{mode.label()}</span>{#if mode.value === current}<Icon
          icon={Tick02Icon}
          size={16}
        />{/if}
    </button>
  {/each}
</PanelFrame>
