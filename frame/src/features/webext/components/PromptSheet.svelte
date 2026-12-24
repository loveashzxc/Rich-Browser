<script lang="ts">
  import type { Snippet } from "svelte";
  import { onMount } from "svelte";
  import { holdChromeModal } from "$domain/surface";

  let {
    labelledby,
    describedby,
    children,
  }: { labelledby: string; describedby: string; children: Snippet } = $props();

  // The page is a native view drawn over the window: it leaves the screen
  // while the question stands, or it would cover it in any layout.
  onMount(() => holdChromeModal());
</script>

<div class="veil">
  <div
    role="alertdialog"
    aria-modal="true"
    aria-labelledby={labelledby}
    aria-describedby={describedby}
    class="sheet"
  >
    {@render children()}
  </div>
</div>

<style>
  .veil {
    position: fixed;
    inset: 0;
    z-index: 51;
    display: grid;
    place-items: center;
    padding: 16px;
    background: color-mix(in srgb, var(--color-canvas) 80%, transparent);
  }

  .sheet {
    box-sizing: border-box;
    inline-size: min(360px, 100%);
    max-height: calc(100vh - 56px);
    overflow-y: auto;
    padding: 16px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-panel);
    background: var(--color-raised);
    box-shadow: var(--shadow-overlay);
    text-align: start;
    animation: sheet-in var(--motion-slow) var(--ease-out) both;
  }

  @keyframes sheet-in {
    from {
      opacity: 0;
      scale: 0.97;
    }
  }
</style>
