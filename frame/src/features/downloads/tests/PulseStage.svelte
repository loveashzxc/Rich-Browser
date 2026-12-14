<script lang="ts">
  import type { DownloadSession } from "$domain/downloads";
  import Pulse from "../components/DownloadPulse.svelte";
  import Icon from "$shared/ui/Icon";
  import { Download04Icon } from "@hugeicons/core-free-icons";
  let { session }: { session: DownloadSession } = $props();
</script>

<button type="button" aria-label="Downloads"
  ><Icon icon={Download04Icon} size={16} /><Pulse {session} /></button
>

<style>
  button {
    display: grid;
    place-items: center;
    position: absolute;
    left: 165px;
    top: 36px;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-control-compact);
    background: var(--color-chrome);
    color: var(--color-text);
  }
</style>
