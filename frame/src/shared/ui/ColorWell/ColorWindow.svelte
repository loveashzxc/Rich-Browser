<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { Cancel01Icon, PaintBoardIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import { hex, hsv } from "./color";

  let {
    anchor,
    value,
    swatches = [],
    change,
    restore,
    close,
  }: {
    /** The control it opens under, and returns the focus to. */
    anchor: HTMLElement;
    /** Lowercase `#rrggbb`. */
    value: string;
    swatches?: readonly { label: string; value: string }[];
    /** Every step; the owner shows it at once and writes it when it rests. */
    change: (color: string) => void;
    /** Back to what it was when the window opened. */
    restore: () => void;
    close: () => void;
  } = $props();

  let window_: HTMLDivElement;
  let field = $state<HTMLDivElement>();
  let dot = $state<HTMLButtonElement>();
  let editing = $state(false);
  // Hue and saturation are kept apart, so a black colour forgets neither.
  let c = $state(untrack(() => hsv(value)));
  $effect(() => {
    const next = value;
    untrack(() => {
      if (hex(c.h, c.s, c.v) !== next) c = hsv(next);
    });
  });
  const apply = () => change(hex(c.h, c.s, c.v));

  function place() {
    const box = anchor.getBoundingClientRect();
    const { offsetWidth: width, offsetHeight: height } = window_;
    const x = Math.min(box.right - width, innerWidth - width - 8);
    const under = box.bottom + 6;
    const y = under + height > innerHeight - 8 ? box.top - height - 6 : under;
    window_.style.left = `${Math.max(8, x)}px`;
    window_.style.top = `${Math.max(8, Math.min(y, innerHeight - height - 8))}px`;
  }

  onMount(() => {
    window_.showPopover();
    place();
    dot?.focus({ preventScroll: true });
  });

  function leave() {
    close();
    void tick().then(() => anchor.focus({ preventScroll: true }));
  }

  const clamp = (n: number) => Math.min(1, Math.max(0, n));
  let drag: { id: number; x: number; y: number; moved: boolean } | undefined;
  function move(event: PointerEvent) {
    if (!field || !drag || drag.id !== event.pointerId) return;
    if (!drag.moved && Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 4) return;
    drag.moved = true;
    const box = field.getBoundingClientRect();
    c.h = clamp((event.clientX - box.left) / box.width) * 359;
    c.s = 1 - clamp((event.clientY - box.top) / box.height);
    apply();
  }
  function arrows(event: KeyboardEvent) {
    if (!event.key.startsWith("Arrow")) return;
    event.preventDefault();
    event.stopPropagation();
    const step = event.shiftKey ? 5 : 1;
    const across = event.key === "ArrowRight" ? step : event.key === "ArrowLeft" ? -step : 0;
    const up = event.key === "ArrowUp" ? step : event.key === "ArrowDown" ? -step : 0;
    c.h = Math.min(359, Math.max(0, c.h + across * 3.59));
    c.s = clamp(c.s + up / 100);
    apply();
  }
  function keys(event: KeyboardEvent) {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (editing) {
        editing = false;
        dot?.focus();
      } else leave();
      return;
    }
    if (event.key !== "Tab") return;
    const stops = [...window_.querySelectorAll<HTMLElement>("button, input")];
    const at = stops.indexOf(document.activeElement as HTMLElement);
    const next = (at + (event.shiftKey ? -1 : 1) + stops.length) % stops.length;
    event.preventDefault();
    stops[next]?.focus();
  }
</script>

<svelte:window
  onresize={place}
  onpointerdown={(event) => {
    if (event.target instanceof Node && !window_.contains(event.target)) close();
  }}
/>

<div
  bind:this={window_}
  class="color-window"
  popover="manual"
  role="dialog"
  aria-label={m.look_color_title()}
  tabindex="-1"
  onkeydown={keys}
>
  <div class="head">
    <Icon icon={PaintBoardIcon} size={16} />
    <h3>{m.look_color_title()}</h3>
    <IconButton
      icon={Cancel01Icon}
      label={m.look_color_close()}
      size={14}
      buttonSize={28}
      onclick={leave}
    />
  </div>
  <div class="field" bind:this={field}>
    <button
      bind:this={dot}
      type="button"
      class="dot"
      style:background={value}
      style:left={(c.h / 359) * 100 + "%"}
      style:top={(1 - c.s) * 100 + "%"}
      aria-label={`${m.folio_hue()} ${Math.round(c.h)}, ${m.folio_sat()} ${Math.round(c.s * 100)}%`}
      onkeydown={arrows}
      onpointerdown={(event) => {
        if (!event.isPrimary || event.button !== 0) return;
        editing = false;
        drag = { id: event.pointerId, x: event.clientX, y: event.clientY, moved: false };
        event.currentTarget.setPointerCapture(event.pointerId);
      }}
      onpointermove={move}
      onpointercancel={() => (drag = undefined)}
      onpointerup={(event) => {
        if (drag?.id !== event.pointerId) return;
        editing = !drag.moved;
        drag = undefined;
      }}
      onclick={(event) => {
        if (!event.detail) editing = true;
      }}
    ></button>
  </div>
  <small>{m.folio_hint()}</small>
  {#if swatches.length}
    <div class="swatches">
      {#each swatches as swatch (swatch.value)}
        <button
          type="button"
          style:background={swatch.value}
          aria-label={swatch.label}
          title={swatch.label}
          aria-pressed={swatch.value === value}
          onclick={() => {
            editing = false;
            change(swatch.value);
          }}
        ></button>
      {/each}
    </div>
  {/if}
  <label class="brightness"
    >{m.folio_val()}<input
      type="range"
      min="0"
      max="100"
      value={Math.round(c.v * 100)}
      style:--full={hex(c.h, c.s, 1)}
      oninput={(event) => {
        c.v = event.currentTarget.valueAsNumber / 100;
        apply();
      }}
    /><output>{Math.round(c.v * 100)}%</output></label
  >
  <div class="foot">
    <button
      type="button"
      class="reset"
      onclick={() => {
        editing = false;
        restore();
      }}>↺ {m.look_reset()}</button
    >
  </div>
  {#if editing}
    {#await import("./ColorPicker.svelte") then loaded}
      <loaded.default
        {value}
        close={() => {
          editing = false;
          dot?.focus();
        }}
        change={(next) => change(next)}
      />
    {:catch}<small role="alert">{m.surface_render_failed()}</small>{/await}
  {/if}
</div>

<style>
  .color-window {
    position: fixed;
    inset: auto;
    box-sizing: border-box;
    width: min(264px, calc(100vw - 16px));
    max-height: calc(100vh - 16px);
    margin: 0;
    overflow: hidden auto;
    padding: 12px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-control-large);
    background: var(--color-float);
    color: var(--color-text);
    box-shadow: var(--shadow-menu);
    font-size: 13px;
  }

  /* The exact picker covers the window's own controls: nothing shows through. */
  .color-window :global(.picker) {
    background: var(--color-float);
  }

  .color-window:popover-open {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  h3 {
    flex: 1;
    margin: 0;
    font-size: 13px;
    font-weight: 600;
  }

  .field {
    position: relative;
    flex: none;
    height: 114px;
    border-radius: var(--radius-suggest-row);

    /* Hue across and saturation down, both literal by job. */
    /* stylelint-disable declaration-property-value-disallowed-list */
    background:
      linear-gradient(transparent, #cfcdd4),
      linear-gradient(90deg, #f0656a, #e8c04a, #55c58a, #45bfd0, #5b7fe8, #a96ae0, #f0656a);
    /* stylelint-enable declaration-property-value-disallowed-list */
    box-shadow: inset 0 0 0 1px var(--color-border);
  }

  button {
    color: inherit;
    cursor: pointer;
  }

  .dot {
    position: absolute;
    translate: -50% -50%;
    width: 21px;
    height: 21px;
    padding: 0;
    border: 3px solid white;
    border-radius: 50%;
    box-shadow: var(--shadow-studio-dot);
    cursor: grab;
    touch-action: none;
  }

  .dot:active {
    cursor: grabbing;
  }

  .swatches {
    display: flex;
    justify-content: space-between;
  }

  .swatches button {
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px var(--color-border);
  }

  .swatches button[aria-pressed="true"] {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
  }

  .brightness {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  input {
    flex: 1;
    min-width: 0;
    height: 10px;
    appearance: none;
    border-radius: var(--radius-inset);
    /* stylelint-disable-next-line declaration-property-value-disallowed-list -- brightness runs from black, literal by job. */
    background: linear-gradient(90deg, black, var(--full));
  }

  input::-webkit-slider-thumb {
    width: 16px;
    height: 16px;
    appearance: none;
    border: 2px solid white;
    border-radius: 50%;
    box-shadow: var(--shadow-thumb-grab);
  }

  output {
    min-width: 34px;
    text-align: end;
    font-variant-numeric: tabular-nums;
  }

  small {
    color: var(--color-muted);
    font-size: 12px;
  }

  .foot {
    padding-top: 8px;
    border-top: 1px solid var(--color-border);
  }

  .reset {
    padding: 4px 6px;
    border-radius: var(--radius-inset);
  }

  .reset:hover {
    background: var(--color-fill-hover);
  }

  button:focus-visible,
  input:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
  }
</style>
