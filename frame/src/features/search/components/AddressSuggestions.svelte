<script lang="ts">
  /** The list under the address field. It hangs over the page, so native cuts
   *  the chrome there for as long as it is open. */
  import { onMount, tick, untrack } from "svelte";
  import * as tabLayout from "$session/tab-layout.svelte";
  import type { OperationAdmission } from "$shared/ipc/bindings";
  import { createAddressSuggestions } from "../lib/address-suggestions.svelte";
  import ResultList from "./ResultList.svelte";

  let {
    tab,
    query,
    field,
    listId,
    onshow,
    onrun,
  }: {
    /** The tab the field stands over; the field mounts another list for
     *  another tab. */
    tab: string | null;
    query: string;
    field: HTMLElement;
    listId: string;
    /** Whether there is a list to see, and the row the keyboard is on. */
    onshow: (shown: boolean, active: string | undefined) => void;
    onrun: (admission: Promise<OperationAdmission>) => void;
  } = $props();

  const suggestions = createAddressSuggestions({
    tab: untrack(() => tab),
    onrun: (admission) => onrun(admission),
  });
  let shown = $derived(suggestions.rows.length > 0);

  onMount(suggestions.mount);
  $effect(() => {
    const value = query;
    untrack(() => suggestions.change(value));
  });
  $effect(() => {
    const active = suggestions.active;
    onshow(shown, shown && active >= 0 ? `${listId}-option-${active}` : undefined);
  });

  const owner = {};
  let sheet = $state<HTMLElement>();
  let list = $state<HTMLElement>();
  let place = $state.raw({ left: 0, top: 0, width: 0, height: 0 });

  /** As wide as the field but never too narrow to read, centred on it and
   *  within the window, down to just above its bottom edge. */
  function measure() {
    const within = sheet?.offsetParent?.getBoundingClientRect();
    if (!within) return;
    const at = field.getBoundingClientRect();
    const width = Math.min(window.innerWidth - 24, Math.max(350, at.width));
    const left = Math.min(
      window.innerWidth - 12 - width,
      Math.max(12, at.left + (at.width - width) / 2),
    );
    place = {
      left: left - within.left,
      top: at.bottom + 8 - within.top,
      width,
      height: Math.max(0, window.innerHeight - at.bottom - 20),
    };
  }

  $effect(() => {
    const element = sheet;
    if (!element) return;
    const again = () => {
      measure();
      tabLayout.showPanel(owner, element);
    };
    const watcher = new ResizeObserver(again);
    watcher.observe(field);
    window.addEventListener("resize", again);
    untrack(again);
    return () => {
      watcher.disconnect();
      window.removeEventListener("resize", again);
      tabLayout.hidePanel(owner);
    };
  });

  /** A key the list takes; anything else is the field's. */
  export function keydown(event: KeyboardEvent): boolean {
    if (!shown) return false;
    if (event.key === "Enter") return suggestions.submit();
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return false;
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return false;
    suggestions.move(event.key === "ArrowDown" ? 1 : -1);
    void tick().then(() =>
      list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" }),
    );
    return true;
  }
</script>

{#if shown}
  <!-- A press in the sheet, on its edge or with a finger too, leaves the
       keyboard where it is: the field losing it is what closes the list. -->
  <div
    bind:this={sheet}
    class="sheet"
    role="presentation"
    style:left="{place.left}px"
    style:top="{place.top}px"
    style:inline-size="{place.width}px"
    style:max-block-size="{place.height}px"
    onmousedown={(event) => event.preventDefault()}
    onpointerleave={() => suggestions.hover(null)}
  >
    <ResultList
      rows={suggestions.rows}
      selected={suggestions.lit}
      query={suggestions.answered}
      {listId}
      busy={suggestions.pending}
      variant="suggest"
      bind:ref={list}
      onhover={suggestions.hover}
      onrun={(row) => suggestions.run(row.id)}
    />
  </div>
{/if}

<style>
  .sheet {
    --row-radius: var(--radius-suggest-row);

    position: absolute;
    z-index: 2;
    box-sizing: border-box;
    padding: 6px;
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
    border-radius: var(--radius-suggest);
    background: color-mix(in srgb, var(--color-raised) var(--wash-raised), transparent);
    backdrop-filter: blur(26px) saturate(127%);
    box-shadow: var(--shadow-suggest);
    transform-origin: 50% 0;
    animation: sheet-in 160ms ease-out backwards;
  }

  @keyframes sheet-in {
    from {
      opacity: 0;
      translate: 0 -6px;
      scale: 0.98;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sheet {
      animation: none;
    }
  }

  :global(:root[data-reduce-motion="true"]) .sheet {
    animation: none;
  }

  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
