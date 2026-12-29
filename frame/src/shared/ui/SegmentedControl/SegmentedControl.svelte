<script lang="ts" module>
  import type { IconSvgElement } from "@hugeicons/svelte";
  export type SegmentedOption = {
    value: string;
    label: string;
    icon?: IconSvgElement;
    disabled?: boolean;
  };
</script>

<script lang="ts">
  import Icon from "../Icon/Icon.svelte";

  let {
    label,
    options,
    value = $bindable(""),
    size = "regular",
    full = false,
    iconOnly = false,
    disabled = false,
    wrap = false,
    onchange,
  }: {
    label: string;
    options: ReadonlyArray<SegmentedOption>;
    value?: string;
    size?: "compact" | "regular";
    /** Fill the inline axis instead of sizing to the widest segment. */
    full?: boolean;
    /** Glyphs alone; each label stays the segment's accessible name and tooltip. */
    iconOnly?: boolean;
    disabled?: boolean;
    /** Take further rows when one does not hold every label whole. */
    wrap?: boolean;
    onchange?: (value: string) => void;
  } = $props();

  let index = $derived(options.findIndex((option) => option.value === value));
  let segments: HTMLButtonElement[] = $state([]);

  // Rows of unequal counts leave no arithmetic for the plate, so it is measured.
  // One row keeps the equal columns of the widest label. Further rows hold at
  // most half the choices, rounded up, stretched to fill: none is left alone
  // under a full row. The control asks for the one-row width whichever it shows,
  // so it can find its way back.
  let root = $state<HTMLElement>();
  let widest = $state(0);
  let single = $state(true);
  let spot = $state.raw<{ x: number; y: number; width: number; height: number }>();

  function place() {
    widest = Math.max(
      0,
      ...segments.filter(Boolean).map((segment) => {
        const style = getComputedStyle(segment);
        // scrollWidth is whole and may round down; a label a fraction over its
        // floor would push the last of an exactly fitting row onto the next.
        const inner = [...segment.children].reduce(
          (sum, child) => sum + Math.max(child.scrollWidth, child.getBoundingClientRect().width),
          0,
        );
        const gaps = parseFloat(style.columnGap) * (segment.children.length - 1);
        return Math.ceil(
          inner + gaps + parseFloat(style.paddingLeft) + parseFloat(style.paddingRight),
        );
      }),
    );
    if (root) {
      const pads = getComputedStyle(root);
      const room = root.clientWidth - parseFloat(pads.paddingLeft) - parseFloat(pads.paddingRight);
      single = room + 0.5 >= widest * options.length;
    }
    const at = segments[Math.max(0, index)];
    spot = at && {
      x: at.offsetLeft,
      y: at.offsetTop,
      width: at.offsetWidth,
      height: at.offsetHeight,
    };
  }

  // Sizes change with the panel, the language and the font; observing also
  // measures once at the start, and again when the choice moves.
  $effect(() => {
    if (!wrap) return;
    void index;
    // A frame later, or the floor it sets would resize what is being observed.
    let frame = 0;
    const sizes = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(place);
    });
    for (const segment of segments.slice(0, options.length)) {
      sizes.observe(segment);
      for (const child of segment.children) sizes.observe(child);
    }
    if (root) sizes.observe(root);
    return () => {
      cancelAnimationFrame(frame);
      sizes.disconnect();
    };
  });

  function pick(next: string) {
    if (next === value) return;
    value = next;
    onchange?.(next);
  }

  // A radio group is chosen with the arrow keys, not tabbed through: the group
  // holds one tab stop and the arrows both move and choose.
  function keydown(event: KeyboardEvent) {
    const step =
      event.key === "ArrowRight" || event.key === "ArrowDown"
        ? 1
        : event.key === "ArrowLeft" || event.key === "ArrowUp"
          ? -1
          : null;
    const at = Math.max(0, index);
    let next: number | null = null;
    if (step !== null) {
      const rtl = getComputedStyle(event.currentTarget as HTMLElement).direction === "rtl";
      next = (at + (rtl ? -step : step) + options.length) % options.length;
    } else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = options.length - 1;
    if (next === null) return;
    event.preventDefault();
    const option = options[next];
    if (!option || option.disabled) return;
    pick(option.value);
    segments[next]?.focus();
  }
</script>

<!--
  One control for every mutually exclusive choice in the product. The chosen
  segment is a single shine plate that travels rather than two fills that swap, so
  the control reads as moving between places instead of repainting — and
  because there is exactly one of these, the appearance picker and the sidebar
  cannot drift apart into two different ideas of what a choice looks like.
-->
<div
  bind:this={root}
  class="segmented"
  role="radiogroup"
  aria-label={label}
  aria-disabled={disabled || undefined}
  data-size={size}
  data-full={full}
  data-icon-only={iconOnly}
  data-wrap={wrap || undefined}
  style:--seg-count={options.length}
  style:--seg-index={Math.max(0, index)}
  style:--seg-widest={wrap && widest ? `${widest}px` : undefined}
  style:--seg-floor={!wrap || !widest
    ? undefined
    : single
      ? `${widest}px`
      : // Too wide for one more than half to share a row.
        `calc(100% / ${Math.ceil(options.length / 2) + 1} + 1px)`}
>
  {#if !wrap}
    <span class="thumb" aria-hidden="true" data-visible={index >= 0}></span>
  {:else if spot}
    <!-- Drawn once measured, so it never travels in from the corner. -->
    <span
      class="thumb"
      aria-hidden="true"
      data-visible={index >= 0}
      style:translate="{spot.x}px {spot.y}px"
      style:width="{spot.width}px"
      style:height="{spot.height}px"
    ></span>
  {/if}
  {#each options as option, at (option.value)}
    <button
      bind:this={segments[at]}
      type="button"
      role="radio"
      class="segment"
      aria-checked={option.value === value}
      tabindex={at === Math.max(0, index) ? 0 : -1}
      disabled={disabled || option.disabled}
      title={iconOnly ? option.label : undefined}
      onclick={() => pick(option.value)}
      onkeydown={keydown}
    >
      {#if option.icon}<Icon icon={option.icon} size={13} />{/if}
      <span class="text">{option.label}</span>
    </button>
  {/each}
</div>

<style>
  .segmented {
    position: relative;
    display: inline-grid;
    grid-auto-flow: column;
    grid-auto-columns: 1fr;
    box-sizing: border-box;
    min-width: 0;
    height: var(--seg-height);
    padding: var(--seg-pad);
    border-radius: var(--seg-radius);
    background: var(--color-fill-hover);
  }

  .segmented[data-size="regular"] {
    --seg-height: var(--control-regular);
    --seg-pad: 3px;
    --seg-radius: var(--radius-control);
  }

  .segmented[data-size="compact"] {
    --seg-height: var(--control-compact);
    --seg-pad: 2px;
    --seg-radius: var(--radius-control-compact);
  }

  .segmented[data-full="true"] {
    display: grid;
    width: 100%;
  }

  /* Sized against the track's padding box, so one translation of the thumb's
     own width lands it exactly on the next segment however many there are. */
  .thumb {
    position: absolute;
    inset-block: var(--seg-pad);
    inset-inline-start: var(--seg-pad);
    width: calc((100% - var(--seg-pad) * 2) / var(--seg-count));
    border-radius: calc(var(--seg-radius) - var(--seg-pad));
    background: var(--segment-thumb);
    box-shadow: var(--shine-top);
    translate: calc(var(--seg-index) * 100%) 0;
    transition:
      translate var(--motion-base) var(--ease-spring),
      scale var(--motion-fast) var(--ease-out);
    pointer-events: none;
  }

  :global([dir="rtl"]) .thumb {
    translate: calc(var(--seg-index) * -100%) 0;
  }

  .thumb[data-visible="false"] {
    visibility: hidden;
  }

  .segmented:active .thumb {
    scale: 0.97;
  }

  .segment {
    position: relative;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    min-width: 0;
    padding-inline: 10px;
    border: 0;
    border-radius: calc(var(--seg-radius) - var(--seg-pad));
    background: transparent;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-body);
    font-weight: 500;
    letter-spacing: -0.006em;
    white-space: nowrap;
    cursor: default;
    outline: none;
    /* stylelint-disable-next-line property-no-vendor-prefix */
    -webkit-user-select: none;
    user-select: none;
    transition: color var(--motion-instant) var(--ease-smooth);
  }

  .text {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .segmented[data-icon-only="true"] .text {
    position: absolute;
    width: 1px;
    height: 1px;
    clip-path: inset(50%);
  }

  /* The side you are not on keeps its glyph a step behind its label, so only
     the chosen segment presents as a whole object. */
  .segment[aria-checked="false"] :global(svg) {
    opacity: 0.65;
  }

  .segment:disabled {
    opacity: 0.34;
  }

  .segment:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .segment:hover:not(:disabled) {
    color: var(--color-text);
  }

  .segment[aria-checked="true"] {
    color: var(--color-accent-text);
  }

  .segmented[data-icon-only="true"] .segment {
    padding-inline: 0;
  }

  .segmented[data-wrap] {
    display: inline-flex;
    flex-wrap: wrap;
    gap: var(--seg-pad) 0;
    width: calc(var(--seg-widest) * var(--seg-count) + var(--seg-pad) * 2);
    max-width: 100%;
    height: auto;
  }

  .segmented[data-wrap][data-full="true"] {
    display: flex;
  }

  .segmented[data-wrap] .segment {
    flex: 1 0 var(--seg-floor, auto);
    min-width: max-content;
    height: calc(var(--seg-height) - var(--seg-pad) * 2);
  }

  .segmented[data-wrap] .thumb {
    inset: 0 auto auto 0;
    transition:
      translate var(--motion-base) var(--ease-spring),
      width var(--motion-base) var(--ease-spring),
      scale var(--motion-fast) var(--ease-out);
  }

  @media (prefers-reduced-motion: reduce) {
    .thumb,
    .segmented[data-wrap] .thumb {
      transition: none;
    }
  }

  @media (forced-colors: active) {
    .segment[aria-checked="true"] {
      outline: 1px solid Highlight;
    }
  }
</style>
