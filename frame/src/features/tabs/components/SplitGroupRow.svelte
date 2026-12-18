<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { ArrowDataTransferHorizontalIcon, ArrowExpand01Icon } from "@hugeicons/core-free-icons";
  import { onDestroy, tick } from "svelte";
  import IconButton from "$shared/ui/IconButton";
  import { tabs as tabDomain } from "$domain/tabs";

  let { members, vertical = false }: { members: readonly string[]; vertical?: boolean } = $props();

  let swapping = $state(false);
  let separating = $state(false);
  let restoreFocus: string | null = null;
  async function separate(event: MouseEvent) {
    if (swapping || separating || members.length < 2) return;
    if (event.detail === 0) restoreFocus = tabDomain.activeId();
    separating = true;
    try {
      const result = await tabDomain.unsplit();
      if (result.outcome === "failed" || result.outcome === "rejected") restoreFocus = null;
    } finally {
      separating = false;
    }
  }

  onDestroy(() => {
    const id = restoreFocus;
    if (id === null) return;
    void tick().then(() => {
      if (document.activeElement !== document.body) return;
      const buttons = document.querySelectorAll<HTMLButtonElement>(
        `[data-zephium-tab-id="${CSS.escape(id)}"] button[aria-current="page"]`,
      );
      Array.from(buttons)
        .find((button) => button.getClientRects().length > 0)
        ?.focus({ preventScroll: true });
    });
  });

  async function swap() {
    const [first, second] = members;
    if (swapping || separating || members.length !== 2 || !first || !second) return;
    swapping = true;
    try {
      await tabDomain.swapSplitPair(first, second);
    } finally {
      swapping = false;
    }
  }
</script>

<div
  class="split-actions"
  class:vertical
  data-split-actions
  role="group"
  aria-label={m.tab_split_group()}
>
  {#if members.length === 2}
    <IconButton
      icon={ArrowDataTransferHorizontalIcon}
      label={m.tab_split_swap()}
      size={14}
      buttonSize={24}
      disabled={swapping || separating}
      onclick={() => void swap()}
    />
  {/if}
  {#if members.length >= 2}
    <IconButton
      icon={ArrowExpand01Icon}
      label={m.tab_split_separate()}
      size={14}
      buttonSize={24}
      disabled={swapping}
      pending={separating}
      onclick={(event) => void separate(event)}
    />
  {/if}
</div>

<style>
  .split-actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
  }

  .split-actions.vertical {
    flex-direction: column;
  }
</style>
