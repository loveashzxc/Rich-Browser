<script lang="ts">
  import { PuzzleIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import { rgbaImage } from "$shared/lib/rgba-image";

  /** `src` is the manifest's icon, for an extension with no action here. */
  let { rgba, src = null }: { rgba: string | null; src?: string | null } = $props();
  let canvas = $state<HTMLCanvasElement>();

  let pixels = $derived(rgbaImage(rgba));

  $effect(() => {
    if (pixels === null || canvas === undefined) return;
    const context = canvas.getContext("2d", { alpha: true });
    context?.putImageData(pixels, 0, 0);
  });
</script>

{#if pixels === null && src}
  <img {src} alt="" class="h-[18px] w-[18px]" />
{:else if pixels === null}
  <Icon icon={PuzzleIcon} size={16} />
{:else}
  <canvas bind:this={canvas} width="32" height="32" class="h-[18px] w-[18px]" aria-hidden="true"
  ></canvas>
{/if}
