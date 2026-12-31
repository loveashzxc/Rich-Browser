<script lang="ts">
  import { onDestroy, tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { preferences, type PreferenceKey } from "$domain/preferences";
  import { folio } from "$domain/appearance";
  import { tabs } from "$domain/tabs";
  import { commands } from "$shared/ipc/bindings";
  import { retryImage } from "$session/newtab-background.svelte";
  import * as tools from "$session/tools.svelte";
  import { IS_WINDOWS } from "$shared/platform";
  import { writer } from "../../lib/preference-writer";
  let { panel = false }: { panel?: boolean } = $props();
  const presets = [
    [],
    ["#4fa1c9"],
    ["#5963cd", "#cc80ac", "#efae65"],
    ["#0b9999", "#4685ca", "#85d2a3"],
    ["#9568ed", "#5088df", "#df94ef"],
    ["#ed72ad"],
  ];
  const names = ["Neutral", "Lagoon", "Dusk", "Jade", "Iris", "Rose"];
  const materials = IS_WINDOWS
    ? [
        { value: "auto", label: m.settings_material_automatic() },
        { value: "mica", label: m.settings_material_mica() },
        { value: "mica_alt", label: m.settings_material_mica_alt() },
        { value: "acrylic", label: m.settings_material_acrylic() },
        { value: "none", label: m.settings_material_none() },
      ]
    : [
        { value: "auto", label: m.settings_material_automatic() },
        { value: "liquid_glass", label: m.settings_material_glass() },
        { value: "vibrancy", label: m.settings_material_vibrancy() },
        { value: "none", label: m.settings_material_solid() },
      ];
  let selected = $state(0),
    editing = $state(false),
    failure = $state(false),
    importing = $state(false);
  let mini = $state<HTMLDivElement>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pending: folio.Colors | undefined;
  let live = true;
  const c = $derived(folio.current(preferences.value("ui.folio-colors")));
  const currentTheme = $derived(preferences.value("appearance"));
  const order: PreferenceKey[] = [
    "ui.folio-colors",
    "ui.density",
    "ui.address-layout",
    "ui.material",
    "appearance",
    "ui.newtab-background",
  ];
  const save = writer(order, (ok) => {
    failure = !ok;
    if (!pending && written && folio.current("") === written) folio.preview(null);
  });
  let written: folio.Colors | undefined;
  function flush() {
    clearTimeout(timer);
    if (!pending) return;
    written = pending;
    pending = undefined;
    save.want({ "ui.folio-colors": JSON.stringify(written) });
  }
  function update(data: Partial<folio.Colors>, now = false) {
    pending = { ...c, ...data };
    folio.preview(pending);
    clearTimeout(timer);
    if (now) flush();
    else timer = setTimeout(flush, 380);
  }
  onDestroy(() => {
    live = false;
    flush();
  });
  function set(key: PreferenceKey, value: string) {
    save.want({ [key]: value });
  }
  function reset() {
    selected = 0;
    editing = false;
    update(folio.neutral(), true);
    save.want({
      "ui.address-layout": "wide",
      "ui.density": "comfortable",
      "ui.material": "auto",
      appearance: "light",
      "ui.newtab-background": "sky",
    });
  }
  async function wallpaper() {
    const owner = tabs.profile()?.id;
    if (!owner || importing) return;
    importing = true;
    failure = false;
    try {
      const result = await commands.mediaImport(owner);
      if (!live || owner !== tabs.profile()?.id) return;
      if (result.status !== "ok") {
        failure = true;
        return;
      }
      if (result.data.kind === "cancelled") return;
      if (result.data.kind !== "imported") {
        failure = true;
        return;
      }
      const item = result.data.record.draft.content;
      if (item.kind !== "media" || item.asset.kind !== "image") {
        failure = true;
        return;
      }
      await preferences.set("ui.newtab-image", item.asset.digest);
      if (!live || owner !== tabs.profile()?.id) return;
      if (preferences.value("ui.newtab-image") !== item.asset.digest) {
        failure = true;
        return;
      }
      retryImage();
      set("ui.newtab-background", "image");
    } catch {
      failure = true;
    } finally {
      importing = false;
    }
  }
  function remove() {
    const colors = [...c.colors],
      points = [...c.points];
    colors.splice(selected, 1);
    points.push(...points.splice(selected, 1));
    selected = Math.max(0, selected - 1);
    editing = false;
    update({ colors, points }, true);
  }
  const clamp = (n: number) => Math.round(Math.min(92, Math.max(8, n)));
  let drag: { id: number; x: number; y: number; moved: boolean } | undefined;
  function move(e: PointerEvent) {
    if (!mini || !drag || drag.id !== e.pointerId) return;
    if (!drag.moved && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 4) return;
    drag.moved = true;
    const r = mini.getBoundingClientRect();
    const points = [...c.points];
    points[selected] = [
      clamp(((e.clientX - r.left) * 100) / r.width),
      clamp(((e.clientY - r.top) * 100) / r.height),
    ];
    update({ points });
  }
  function keys(e: KeyboardEvent, i: number) {
    if (!e.key.startsWith("Arrow")) return;
    e.preventDefault();
    e.stopPropagation();
    selected = i;
    const [x, y] = c.points[i]!,
      points = [...c.points],
      step = e.shiftKey ? 5 : 1;
    points[i] = [
      clamp(x + (e.key === "ArrowRight" ? step : e.key === "ArrowLeft" ? -step : 0)),
      clamp(y + (e.key === "ArrowDown" ? step : e.key === "ArrowUp" ? -step : 0)),
    ];
    update({ points });
  }
  function close() {
    editing = false;
    flush();
    void tick().then(() => mini?.querySelectorAll("button")[selected]?.focus());
  }
</script>

<svelte:window
  onpointerdown={(e) => {
    if (editing && e.target instanceof Element && !e.target.closest("[data-folio-picker],.dot")) {
      editing = false;
      flush();
    }
  }}
/>
<div class="studio" class:panel>
  {#snippet segment(key: PreferenceKey, options: string[][], label: string, setting?: string)}
    <div class="seg" role="group" aria-label={label} data-setting={setting}>
      {#each options as option, index (option[0])}
        <button
          type="button"
          aria-pressed={preferences.value(key) === option[0]}
          onkeydown={key === "appearance"
            ? (event) => {
                if (event.altKey || event.ctrlKey || event.metaKey || event.isComposing) return;
                const step =
                  event.key === "ArrowRight" || event.key === "ArrowDown"
                    ? 1
                    : event.key === "ArrowLeft" || event.key === "ArrowUp"
                      ? -1
                      : 0;
                if (!step) return;
                event.preventDefault();
                event.stopPropagation();
                const next = (index + step + options.length) % options.length;
                event.currentTarget.parentElement?.querySelectorAll("button")[next]?.focus();
                set(key, options[next]![0]!);
              }
            : undefined}
          onclick={() => set(key, option[0]!)}>{option[1]}</button
        >
      {/each}
    </div>
  {/snippet}
  {#snippet palette()}
    <div class="palette">
      {#each presets as colors, i (names[i])}
        <button
          type="button"
          aria-label={names[i]}
          title={names[i]}
          aria-pressed={colors.join() === c.colors.join()}
          onclick={() => {
            selected = 0;
            editing = false;
            update({ colors: [...colors], points: folio.neutral().points }, true);
          }}
          ><i
            style:background={colors.length > 1
              ? "linear-gradient(120deg," + colors.join(",") + ")"
              : (colors[0] ?? "var(--color-chrome)")}
          ></i></button
        >
      {/each}
      {#if panel}
        <button
          type="button"
          aria-label={m.folio_add()}
          disabled={c.colors.length >= 3}
          onclick={() => {
            selected = c.colors.length;
            const points = [...c.points];
            update({ colors: [...c.colors, "#7ca9da"], points }, true);
            editing = true;
          }}>+</button
        >
        <button
          type="button"
          aria-label={m.folio_remove()}
          disabled={!c.colors.length}
          onclick={remove}>−</button
        >
      {/if}
    </div>
  {/snippet}
  {#snippet material()}
    <label class="field" data-setting="appearance.material"
      >{panel ? m.settings_material() : m.folio_material()}<span class="pick"
        ><select
          value={preferences.value("ui.material")}
          onchange={(e) => set("ui.material", e.currentTarget.value)}
          >{#each materials as item (item.value)}<option value={item.value}>{item.label}</option
            >{/each}</select
        ><svg viewBox="0 0 10 6" aria-hidden="true"><path d="m1 1 4 4 4-4" /></svg></span
      ></label
    >
  {/snippet}
  {#snippet density()}{@render segment(
      "ui.density",
      [
        ["compact", m.folio_compact()],
        ["comfortable", m.folio_balance()],
        ["roomy", m.folio_roomy()],
      ],
      m.folio_density(),
      "appearance.density",
    )}{/snippet}
  {#if panel}
    <div
      class="mini"
      class:washed={c.colors.length > 0}
      bind:this={mini}
      style:background-image={folio.wash(c)}
    >
      <span class="mini-field" aria-hidden="true"
        ><svg viewBox="0 0 10 10"
          ><path d="M6.6 6.6 9 9M7.5 4.2a3.3 3.3 0 1 1-6.600 0 3.3 3.3 0 0 1 6.600 0Z" /></svg
        ><svg viewBox="0 0 10 10"><path d="m3.500 1.500 3.500 3.500-3.500 3.500" /></svg></span
      >
      {#each c.colors as color, i (i)}
        <button
          type="button"
          class="dot"
          style:background={color}
          style:left={c.points[i]![0] + "%"}
          style:top={c.points[i]![1] + "%"}
          aria-label={m.folio_color() + " " + (i + 1) + " " + color}
          aria-pressed={selected === i}
          onkeydown={(e) => keys(e, i)}
          onpointerdown={(e) => {
            if (!e.isPrimary || e.button !== 0) return;
            selected = i;
            editing = false;
            drag = { id: e.pointerId, x: e.clientX, y: e.clientY, moved: false };
            e.currentTarget.setPointerCapture(e.pointerId);
          }}
          onpointermove={move}
          onpointercancel={() => {
            drag = undefined;
            flush();
          }}
          onpointerup={(e) => {
            if (drag?.id === e.pointerId) {
              editing = !drag.moved;
              drag = undefined;
              flush();
            }
          }}
          onclick={(e) => {
            if (!e.detail) {
              selected = i;
              editing = true;
            }
          }}
        ></button>
      {/each}
    </div>
    <small class="hint">{c.colors.length ? m.folio_hint() : m.folio_hint_empty()}</small>
    {#if editing && c.colors[selected]}
      {#await import("$shared/ui/ColorWell/ColorPicker.svelte") then loaded}
        <loaded.default
          value={c.colors[selected]!}
          {close}
          change={(hex) => {
            const colors = [...c.colors];
            colors[selected] = hex;
            update({ colors });
          }}
        />
      {:catch}<small role="alert">{m.surface_render_failed()}</small>{/await}
    {/if}
    {@render palette()}
    <label class="field"
      >{m.folio_intensity()}<input
        type="range"
        min="0"
        max="60"
        value={c.strength}
        oninput={(e) => update({ strength: e.currentTarget.valueAsNumber })}
        onchange={flush}
      /><output>{c.strength}%</output></label
    >
    {@render material()}
    <div class="field">
      {m.folio_address()}{@render segment(
        "ui.address-layout",
        [
          ["wide", m.folio_wide()],
          ["float", m.folio_float()],
        ],
        m.folio_address(),
      )}
    </div>
    <div class="field stacked">{m.folio_density()}{@render density()}</div>
    <div class="field">
      <button type="button" disabled={importing} onclick={wallpaper}>{m.folio_wall()}</button>
      {#if preferences.value("ui.newtab-background") === "image"}<button
          type="button"
          aria-label={m.ntp_reset()}
          onclick={() => set("ui.newtab-background", "sky")}>×</button
        >{/if}
    </div>
    <div class="field end">
      <button type="button" onclick={reset}>↺ {m.folio_reset()}</button><button
        type="button"
        aria-label={m.look_mode()}
        onclick={() =>
          set("appearance", document.documentElement.dataset.theme === "light" ? "dark" : "light")}
        >{currentTheme === "dark" ? "☼" : "☾"}</button
      >
    </div>
  {:else}
    <div class="live" style:--folio-wash={folio.wash(c)} style:--folio-amount={c.strength / 100}>
      <div class="window">
        <div class="bar"><i></i><i></i><i></i></div>
        <div
          class="address"
          class:compact={preferences.value("ui.address-layout") === "float"}
        ></div>
        <div class="page">
          <div
            class="mock"
            class:center={preferences.value("ui.newtab-search-position") === "center"}
          >
            ⌕ <span>›</span>
          </div>
        </div>
      </div>
    </div>
    <div class="rows">
      <div class="field">
        {m.look_mode()}{@render segment(
          "appearance",
          [
            ["light", m.theme_light()],
            ["dark", m.theme_dark()],
            ["system", m.theme_system()],
          ],
          m.look_mode(),
          "appearance.theme",
        )}
      </div>
      <div class="field">
        {m.folio_color()}<button
          type="button"
          onclick={(e) => tools.open("appearance", e.currentTarget)}
          ><i style:background={c.colors[0] ?? "var(--color-accent)"}></i>{m.folio_studio()} ›</button
        >
      </div>
      <div class="field">{m.folio_palette()}{@render palette()}</div>
      {@render material()}
      <div class="field">{m.folio_density()}{@render density()}</div>
    </div>
  {/if}
  {#if failure}<small role="alert">{m.settings_save_error()}</small>{/if}
</div>

<style>
  .studio {
    font-size: 13px;
    color: var(--color-text);
    position: relative;
    min-width: 0;
  }

  .panel {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  button,
  select {
    cursor: pointer;
    color: inherit;
  }

  button {
    border-radius: var(--radius-inset);
    padding: 5px 8px;
    transition: background 0.14s;
  }

  .field,
  .palette,
  .seg,
  .field button {
    display: flex;
    align-items: center;
    gap: 9px;
  }

  .field,
  .palette {
    justify-content: space-between;
  }

  .field {
    flex-wrap: wrap;
  }

  .rows {
    background: var(--color-surface);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-settings-rows);
    padding: 0 14px;
    margin-bottom: 24px;
  }

  /* Square, so that the line over a row stays straight to its ends. */
  .rows .field {
    min-height: calc(var(--u) + 24px);
    padding: var(--g) 0;
    border-radius: 0;
  }

  .rows .field + .field,
  .end {
    border-top: 1px solid var(--color-border);
  }

  .end {
    padding-top: 10px;
  }

  .palette {
    gap: 2px;
    flex-wrap: wrap;
  }

  button:hover {
    background: var(--color-fill-hover);
  }

  button:disabled {
    opacity: 0.34;
    cursor: default;
  }

  select {
    border-radius: var(--radius-studio-segment-panel-thumb);
    background: var(--color-fill);
    padding: 7px 12px;
  }

  .panel select {
    border-radius: var(--radius-studio-segment);
  }

  button:focus-visible,
  select:focus-visible,
  input:focus-visible {
    outline: 2px solid var(--color-accent);
  }

  /* As every other choice in Settings: one width, one arrow. */
  .pick {
    display: grid;
    align-items: center;
    max-inline-size: 100%;
  }

  .pick > * {
    grid-area: 1 / 1;
  }

  .pick select {
    appearance: none;
    padding-inline-end: 32px;
    text-overflow: ellipsis;
  }

  .pick svg {
    justify-self: end;
    inline-size: 10px;
    block-size: 6px;
    margin-inline-end: 12px;
    fill: none;
    stroke: var(--color-muted);
    stroke-linecap: round;
    stroke-linejoin: round;
    stroke-width: 1.5;
    pointer-events: none;
  }

  .rows .pick {
    inline-size: 228px;
  }

  .rows .pick select {
    inline-size: 100%;
    block-size: 32px;
    padding-block: 0;
    border-radius: var(--radius-panel-field);
    background: var(--color-fill-hover);
    font-size: 12.5px;
  }

  .palette button {
    padding: 3px;
    font-size: 20px;
    line-height: 26px;
    min-width: 29px;
    border-radius: 100%;
  }

  i {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px var(--color-border);
  }

  .palette i {
    height: 26px;
    width: 26px;
  }

  .palette button[aria-pressed="true"] {
    box-shadow: 0 0 0 2px var(--color-accent);
  }

  .seg {
    border-radius: var(--radius-studio-segment);
    background: var(--color-fill);
    padding: 3px;
    gap: 0;
  }

  .stacked .seg {
    flex: 1 0 100%;
  }

  .seg button {
    font-size: 12px;
    flex: auto;
    justify-content: center;
    height: calc(var(--u) - 5px);
    padding: 0 10px;
    border-radius: var(--radius-inset);
  }

  .panel .seg {
    border-radius: var(--radius-control);
  }

  .panel .seg button {
    border-radius: var(--radius-studio-segment-panel-thumb);
  }

  .seg button[aria-pressed="true"] {
    background: var(--color-raised);
    color: var(--color-accent-text);
    box-shadow: var(--shadow-studio-segment);
  }

  .panel .seg button[aria-pressed="true"] {
    box-shadow: var(--shadow-studio-segment-panel);
  }

  option {
    background: var(--color-surface);
    color: var(--color-text);
  }

  input[type="range"] {
    accent-color: var(--color-accent);
    min-width: 45px;
    flex: 1;
  }

  small {
    font-size: 12px;
    color: var(--color-muted);
  }

  output {
    font-variant-numeric: tabular-nums;
    min-width: 32px;
  }

  .mini {
    height: 126px;
    position: relative;
    border-radius: var(--radius-suggest-row);
    background: var(--color-chrome);
    box-shadow: inset 0 0 0 1px var(--color-border);
  }

  .hint {
    font-size: 12.5px;
  }

  /* The window in small, in its own colours: the frame, the page in it and
     the field on the page. Points stand over all of it. */
  .mini::before,
  .mini::after {
    content: "";
    position: absolute;
    inset: 23% 4% 6%;
    background: var(--color-page);
    border-radius: var(--radius-studio-glass);
    pointer-events: none;
  }

  .mini::after {
    inset: 7% auto auto 5%;
    width: 32%;
    height: 10%;
    background: var(--color-fill-hover);
    border-radius: var(--radius-studio-chip);
  }

  /* The colours being placed have to show through the page. */
  .mini.washed::before {
    background: color-mix(in srgb, var(--color-page) 62%, transparent);
  }

  .mini-field {
    position: absolute;
    inset: 58.5% auto auto 50%;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    box-sizing: border-box;
    inline-size: 174px;
    max-inline-size: 80%;
    block-size: 22px;
    padding-inline: 8px;
    border-radius: var(--radius-studio-glass);
    background: var(--color-surface);
    box-shadow: inset 0 0 0 1px var(--color-border);
    color: var(--color-muted);
    pointer-events: none;
    translate: -50% -50%;
  }

  .mini-field svg {
    inline-size: 10px;
    block-size: 10px;
    fill: none;
    stroke: currentcolor;
    stroke-linecap: round;
  }

  .mini .dot {
    position: absolute;
    translate: -50% -50%;
    width: 23px;
    height: 23px;
    border: 3px solid white;
    padding: 0;
    box-shadow: var(--shadow-studio-dot);
    border-radius: 50%;
    cursor: grab;
    touch-action: none;
    z-index: 1;
  }

  .dot[aria-pressed="true"] {
    outline: 1px solid var(--color-border);
    z-index: 2;
  }

  .dot:active {
    cursor: grabbing;
  }

  .live {
    height: 186px;
    /* stylelint-disable-next-line declaration-property-value-disallowed-list -- fixed preview backdrop, theme-independent by job. */
    background: linear-gradient(120deg, #c8c0c5, #ead6cc 48%, #c9b9af);
    border-radius: var(--radius-settings-live);
    display: grid;
    place-items: end center;
    overflow: hidden;
    margin-bottom: 18px;
  }

  .window {
    width: 72%;
    height: 88%;
    background: var(--color-chrome);
    border-radius: var(--radius-studio-window) var(--radius-studio-window) 0 0;
    padding: 6px;
    box-shadow: var(--shadow-raised);
    position: relative;
    isolation: isolate;
  }

  .window::before {
    content: "";
    position: absolute;
    inset: 0;
    background: var(--folio-wash, none);
    opacity: var(--folio-amount, 0);
    z-index: -1;
  }

  .bar {
    display: flex;
    align-items: center;
    gap: 4px;
    height: calc(var(--u) * 0.5);
  }

  .bar i {
    width: 14%;
    height: 100%;
    border-radius: var(--radius-studio-chip);
    background: var(--color-fill-hover);
    box-shadow: none;
  }

  .bar i:first-child {
    margin-left: 8%;
    background: var(--color-surface);
  }

  .address {
    border-radius: var(--radius-studio-glass);
    margin: 6px auto;
    height: calc(var(--u) * 0.44);
    background: var(--color-fill-hover);
  }

  .address.compact {
    width: 54%;
  }

  .page {
    border-radius: var(--radius-inset);
    background: var(--color-page);
    height: 100%;
    padding-top: min(12%, calc(var(--u) * 1.5));
  }

  .mock {
    width: 56%;
    margin: auto;
    border-radius: var(--radius-studio-segment);
    display: flex;
    justify-content: space-between;
    background: var(--color-surface);
    box-shadow: var(--shadow-card);
    padding: 5px 12px;
    color: var(--color-muted);
  }

  .mock.center {
    transform: translateY(12px);
  }

  @media (prefers-reduced-motion: reduce) {
    button {
      transition: none;
    }
  }
</style>
