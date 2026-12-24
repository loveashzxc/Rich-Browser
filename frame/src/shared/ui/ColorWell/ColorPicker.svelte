<script lang="ts">
  import { onMount, untrack } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { hsv, hex } from "./color";
  let {
    value,
    change,
    close,
  }: { value: string; change: (color: string) => void; close: () => void } = $props();
  let c = $state(untrack(() => hsv(value))),
    text = $state(untrack(() => value));
  let input: HTMLInputElement;
  onMount(() => input.focus());
  function apply() {
    text = hex(c.h, c.s, c.v);
    change(text);
  }
  function point(e: PointerEvent & { currentTarget: HTMLButtonElement }) {
    const el = e.currentTarget;
    if (e.type === "pointerdown") el.setPointerCapture(e.pointerId);
    if (!el.hasPointerCapture(e.pointerId)) return;
    const r = el.getBoundingClientRect();
    c.s = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width));
    c.v = 1 - Math.max(0, Math.min(1, (e.clientY - r.top) / r.height));
    apply();
  }
  function key(e: KeyboardEvent) {
    if (!e.key.startsWith("Arrow")) return;
    e.preventDefault();
    e.stopPropagation();
    const step = e.shiftKey ? 0.1 : 0.01;
    c.s = Math.max(
      0,
      Math.min(1, c.s + (e.key === "ArrowRight" ? step : e.key === "ArrowLeft" ? -step : 0)),
    );
    c.v = Math.max(
      0,
      Math.min(1, c.v + (e.key === "ArrowUp" ? step : e.key === "ArrowDown" ? -step : 0)),
    );
    apply();
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape") {
      e.preventDefault();
      close();
    }
  }}
/>
<div class="picker" role="group" aria-label={m.folio_color()} data-folio-picker>
  <button
    class="sv"
    type="button"
    aria-label={m.folio_sat() +
      " " +
      Math.round(c.s * 100) +
      "%, " +
      m.folio_val() +
      " " +
      Math.round(c.v * 100) +
      "%"}
    style:background-color={"hsl(" + c.h + " 100% 50%)"}
    onpointerdown={point}
    onpointermove={point}
    onkeydown={key}><i style:left={c.s * 100 + "%"} style:top={(1 - c.v) * 100 + "%"}></i></button
  >
  <input
    type="range"
    min="0"
    max="359"
    aria-label={m.folio_hue()}
    value={c.h}
    oninput={(e) => {
      c.h = e.currentTarget.valueAsNumber;
      apply();
    }}
  />
  <div class="hex">
    <span style:background={value}></span><input
      bind:this={input}
      aria-label="HEX"
      maxlength="7"
      value={text}
      aria-invalid={!/^#?[0-9a-f]{6}$/i.test(text)}
      oninput={(e) => {
        text = e.currentTarget.value;
        if (/^#?[0-9a-f]{6}$/i.test(text)) {
          const next = "#" + text.replace("#", "");
          c = hsv(next);
          change(next.toLowerCase());
        }
      }}
      onkeydown={(e) => {
        if (e.key === "Enter" && /^#?[0-9a-f]{6}$/i.test(text)) close();
      }}
    />
    <button type="button" aria-label={m.tool_close()} onclick={close}>×</button>
  </div>
</div>

<style>
  .picker {
    position: absolute;
    inset: 44px auto auto 50%;
    transform: translateX(-50%);
    width: min(270px, 95%);
    border-radius: var(--radius-control-large);
    background: var(--color-menu);
    backdrop-filter: blur(20px);
    padding: 13px;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 12px;
    box-shadow: var(--shadow-menu);
    z-index: 3;
  }

  .sv {
    height: 130px;
    border-radius: var(--radius-control);
    position: relative;
    touch-action: none;
    cursor: crosshair;
    background-image:
      linear-gradient(transparent, black), linear-gradient(90deg, white, transparent);
  }

  i {
    position: absolute;
    width: 14px;
    height: 14px;
    border: 2px solid white;
    box-shadow: var(--shadow-thumb-grab);
    border-radius: 50%;
    translate: -50% -50%;
    pointer-events: none;
  }

  input[type="range"] {
    appearance: none;
    width: 100%;
    height: 12px;
    border-radius: var(--radius-inset);
    /* stylelint-disable-next-line declaration-property-value-disallowed-list -- the hue spectrum is literal by job. */
    background: linear-gradient(90deg, red, #ff0, #0f0, cyan, blue, magenta, red);
  }

  input::-webkit-slider-thumb {
    appearance: none;
    width: 16px;
    height: 16px;
    border: 2px solid white;
    border-radius: 100%;
    box-shadow: var(--shadow-thumb-grab);
  }

  .hex {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .hex span {
    width: 26px;
    height: 26px;
    border-radius: var(--radius-inset);
    box-shadow: inset 0 0 0 1px var(--color-border);
  }

  .hex input {
    min-width: 0;
    flex: 1;
    background: var(--color-fill);
    padding: 7px 10px;
    border-radius: var(--radius-control-compact);
    font: 13px monospace;
  }

  .hex input[aria-invalid="true"] {
    outline: 1px solid var(--color-danger);
  }

  .hex button {
    width: 29px;
    height: 29px;
    border-radius: var(--radius-control-compact);
    font-size: 18px;
  }

  .hex button:hover {
    background: var(--color-fill-hover);
  }
</style>
