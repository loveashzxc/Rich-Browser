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
      if (document.activeElement !== document.body || tabDomain.splitGroup() !== null) return;
      const buttons = document.querySelectorAll<HTMLButtonElement>(
        `[data-zephium-tab-id="${CSS.escape(id)}"] button[aria-current="page"]`,
      );
      const button = Array.from(buttons).find(
        (candidate) => !candidate.disabled && candidate.getClientRects().length > 0,
      );
      if (!button) return;
      for (let parent = button.parentElement; parent; parent = parent.parentElement) {
        const style = getComputedStyle(parent);
        const bounds = parent.getBoundingClientRect();
        const rect = button.getBoundingClientRect();
        const left = bounds.left + parent.clientLeft;
        const top = bounds.top + parent.clientTop;
        const dx =
          rect.left < left ? rect.left - left : Math.max(0, rect.right - left - parent.clientWidth);
        const dy =
          rect.top < top ? rect.top - top : Math.max(0, rect.bottom - top - parent.clientHeight);
        parent.scrollBy({
          left: /auto|scroll|hidden/.test(style.overflowX) ? dx : 0,
          top: /auto|scroll|hidden/.test(style.overflowY) ? dy : 0,
          behavior: "instant",
        });
      }
      button.focus({ preventScroll: true });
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
    padding: 2px;
    border-radius: var(--radius-row);
    background-color: var(--color-fill);
    box-shadow: inset 0 0 0 1px var(--color-menu-separator);
  }

  .split-actions.vertical {
    flex-direction: column;
  }
</style>
