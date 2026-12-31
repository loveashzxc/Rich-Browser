<script lang="ts">
  import { PictureInPictureOnIcon } from "@hugeicons/core-free-icons";
  import { settle } from "$domain/operations";
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import IconButton from "$shared/ui/IconButton";
  import Translation from "./Translation.svelte";

  let { translate }: { translate: boolean } = $props();

  // The name says what the press does; the tab's own state says it is done.
  const video = $derived(tabs.activeTab()?.video);
</script>

{#if video}
  <IconButton
    icon={PictureInPictureOnIcon}
    label={video === "window" ? m.video_window_back() : m.video_window()}
    size={16}
    buttonSize={28}
    active={video === "window"}
    onclick={() => void settle(commands.tabVideoWindow(tabs.activeId() ?? ""))}
  />
{/if}
{#if translate}<Translation />{/if}
