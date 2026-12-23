<script lang="ts">
  /** The one mark of the pages shown side by side: which of them is current,
   *  and, pressed, what can be done about them. */
  import { onDestroy, tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { chromeMenu } from "$domain/chrome-menu";
  import { tabs } from "$domain/tabs";
  import SplitGlyph from "$shared/ui/SplitGlyph";

  let {
    id,
    joined = false,
  }: {
    id: string;
    /** It stands for the whole contour rather than for its own tab. */
    joined?: boolean;
  } = $props();

  const members = $derived(tabs.splitGroup()?.members ?? []);
  const current = $derived(members.indexOf(joined ? (tabs.activeId() ?? id) : id));

  let asked = $state(false);
  let pressedOpen = false;
  let restoreFocus: string | null = null;
  const expanded = $derived(asked && chromeMenu.current() !== null);
  $effect(() => {
    if (chromeMenu.current() === null) return;
    return () => (asked = false);
  });

  function open(event: MouseEvent & { currentTarget: HTMLButtonElement }) {
    event.preventDefault();
    event.stopPropagation();
    if (pressedOpen && event.type === "click") {
      pressedOpen = false;
      return;
    }
    restoreFocus = event.detail === 0 ? tabs.activeId() : null;
    const box = event.currentTarget.getBoundingClientRect();
    asked = true;
    tabs.openSplitMenu(id, box.left, box.bottom + 4);
  }

  // Once the tabs are apart the mark is gone; a keyboard that was on it goes
  // to the tab in front.
  onDestroy(() => {
    const active = restoreFocus;
    if (active === null) return;
    void tick().then(() => {
      if (document.activeElement !== document.body || tabs.splitGroup() !== null) return;
      const buttons = document.querySelectorAll<HTMLButtonElement>(
        `[data-zephium-tab-id="${CSS.escape(active)}"] button[aria-current="page"]`,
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
</script>

<button
  type="button"
  class="split-seam"
  data-split-seam
  style:--split-count={members.length}
  title={m.tab_split_actions()}
  aria-label={m.tab_split_actions()}
  aria-haspopup="menu"
  aria-expanded={expanded}
  onpointerdown={() => (pressedOpen = expanded)}
  onclick={open}
  oncontextmenu={open}><SplitGlyph count={members.length} {current} /></button
>

<style>
  .split-seam {
    display: grid;
    flex: none;
    place-items: center;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    border-radius: var(--radius-inset);
    background: transparent;
    color: var(--color-muted);
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .split-seam:hover,
  .split-seam[aria-expanded="true"] {
    background: var(--row-hover);
    color: var(--color-text);
  }
</style>
