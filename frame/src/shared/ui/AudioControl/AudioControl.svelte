<script lang="ts">
  import { VolumeHighIcon, VolumeOffIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  type AudioDisplayState = {
    muted: boolean;
    can_mute: boolean;
    volume?: number;
    volume_refused?: boolean;
  };

  let {
    audio,
    size,
    offset,
    place = "corner",
    onToggle,
    onVolume,
  }: {
    audio: AudioDisplayState;
    /** The favicon this rides on, in pixels. */
    size: number;
    /** The favicon's inline start inside the host; centred when absent. */
    offset?: number;
    /** `inline` stands as its own speaker before the favicon; `narrow` is the
     *  corner mark that takes its place on a tab too narrow for both. */
    place?: "corner" | "inline" | "narrow";
    /** Asks for the opposite of the mute shown; native state answers. */
    onToggle: (muted: boolean) => void;
    /** Asks for the tab's own volume, in percent. */
    onVolume?: (percent: number) => void;
  } = $props();

  // The level just asked for, shown for a moment in the speaker's title.
  let asked = $state<number | null>(null);
  let hide: ReturnType<typeof setTimeout> | undefined;
  function turn(event: WheelEvent) {
    if (!onVolume || !audio.can_mute || event.deltaY === 0) return;
    event.preventDefault();
    event.stopPropagation();
    const from = asked ?? audio.volume ?? 100;
    const next = Math.min(100, Math.max(0, from + (event.deltaY < 0 ? 5 : -5)));
    asked = next;
    clearTimeout(hide);
    hide = setTimeout(() => (asked = null), 1000);
    onVolume(next);
  }
  function wheel(node: HTMLElement) {
    node.addEventListener("wheel", turn, { passive: false });
    return () => node.removeEventListener("wheel", turn);
  }

  // Said for a moment each time the page turns out to have nothing to turn.
  let refused = $derived(audio.volume_refused === true);
  let saying = $state(false);
  $effect(() => {
    if (!refused) return;
    saying = true;
    const done = setTimeout(() => (saying = false), 3000);
    return () => {
      clearTimeout(done);
      saying = false;
    };
  });
  let level = $derived(saying ? m.tab_volume_refused() : asked === null ? null : `${asked}%`);

  // In the top layer, so that no row or strip cuts it off.
  function float(node: HTMLElement) {
    const under = node.parentElement!.getBoundingClientRect();
    node.showPopover();
    const { offsetWidth: width, offsetHeight: height } = node;
    const x = under.x + (under.width - width) / 2;
    const y = under.bottom + height > innerHeight ? under.top - height : under.bottom;
    node.style.left = `${Math.max(4, Math.min(x, innerWidth - width - 4))}px`;
    node.style.top = `${y}px`;
  }

  let status = $derived(audio.muted ? m.tab_audio_muted() : m.tab_audio_playing());
  let icon = $derived(audio.muted ? VolumeOffIcon : VolumeHighIcon);
</script>

<!--
  A tab with a title has room for a speaker of its own before the site's mark.
  A tab that is its mark alone says it in the favicon's corner: a small disc,
  and the whole mark becomes the speaker while the pointer is on it. The host
  carries `data-audio-host` so the favicon can step aside (styles/favicon.css).
-->
{#snippet pill()}
  {#if level !== null}
    {#key level}
      <span class="audio-level" role="status" popover="manual" {@attach float}>
        {level}
      </span>
    {/key}
  {/if}
{/snippet}

{#if place === "inline"}
  <button
    type="button"
    class="audio-speaker"
    data-audio-mark
    data-inline
    data-muted={audio.muted || undefined}
    style:--audio-lead={offset === undefined ? undefined : `${offset}px`}
    title={status}
    aria-label={audio.muted ? m.tab_unmute() : m.tab_mute()}
    aria-pressed={audio.muted}
    onclick={(event) => {
      event.stopPropagation();
      onToggle(!audio.muted);
    }}
    onpointerdown={(event) => event.stopPropagation()}
    oncontextmenu={(event) => event.stopPropagation()}
    data-zephium-audio-control
    {@attach wheel}
  >
    <Icon {icon} size={16} />
    {@render pill()}
  </button>
{:else if audio.can_mute}
  <button
    type="button"
    class="audio-mark"
    data-audio-mark
    data-narrow={place === "narrow" || undefined}
    data-muted={audio.muted || undefined}
    data-placed={offset !== undefined || undefined}
    style:--audio-mark={`${size}px`}
    style:--audio-offset={offset === undefined ? undefined : `${offset}px`}
    title={status}
    aria-label={audio.muted ? m.tab_unmute() : m.tab_mute()}
    aria-pressed={audio.muted}
    onclick={(event) => {
      event.stopPropagation();
      onToggle(!audio.muted);
    }}
    onpointerdown={(event) => event.stopPropagation()}
    oncontextmenu={(event) => event.stopPropagation()}
    data-zephium-audio-control
    {@attach wheel}
  >
    <span class="audio-glyph"><Icon {icon} size={Math.round(size * 0.9)} /></span>
    <span class="audio-badge"><Icon {icon} size={10} strokeWidth={2.2} /></span>
    {@render pill()}
  </button>
{:else}
  <span
    class="audio-mark"
    data-muted={audio.muted || undefined}
    data-placed={offset !== undefined || undefined}
    style:--audio-mark={`${size}px`}
    style:--audio-offset={offset === undefined ? undefined : `${offset}px`}
    role="img"
    title={status}
    aria-label={status}
    data-zephium-audio-control
  >
    <span class="audio-badge"><Icon {icon} size={10} strokeWidth={2.2} /></span>
  </span>
{/if}

<style>
  .audio-level {
    position: fixed;
    inset: auto;
    max-inline-size: 180px;
    margin: 0;
    padding: 1px 6px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-control);
    background: var(--color-raised);
    color: var(--color-text);
    font-size: 11px;
    line-height: 16px;
    pointer-events: none;
  }

  .audio-mark {
    --audio-pad: 3px;

    position: absolute;
    inset: 0;
    z-index: 1;
    display: block;
    inline-size: calc(var(--audio-mark) + 2 * var(--audio-pad));
    block-size: calc(var(--audio-mark) + 2 * var(--audio-pad));
    margin: auto;
    padding: 0;
    border: 0;
    border-radius: var(--radius-control-compact);
    background: transparent;
    color: var(--color-label-secondary);
    cursor: default;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .audio-mark[data-placed] {
    inset-inline: calc(var(--audio-offset) - var(--audio-pad)) auto;
  }

  span.audio-mark {
    pointer-events: none;
  }

  /* The button alone is the hit area, and it never moves or resizes: what it
     draws shrinks, fades and grows inside it, but cannot take the pointer, or
     the badge scaling away from under the pointer would end the hover that
     scaled it. The badge hangs past the box by its offset; the box reaches
     out to it rather than leaving a strip that is drawn but not pressable. */
  button.audio-mark::after {
    content: "";
    position: absolute;
    inset: 0;
    inset-block-end: -2px;
    inset-inline-end: -2px;
  }

  .audio-glyph,
  .audio-badge {
    position: absolute;
    display: grid;
    place-items: center;
    pointer-events: none;
  }

  .audio-glyph {
    inset: 0;
    opacity: 0;
    scale: 0.6;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      scale var(--motion-base) var(--ease-spring);
  }

  /* The disc sits in a notch the favicon cuts for it, so it reads on any
     ground, light or dark, without a ring of its own. */
  .audio-badge {
    inset-block-end: -2px;
    inset-inline-end: -2px;
    inline-size: 15px;
    block-size: 15px;
    border-radius: var(--radius-capsule);
    background: var(--color-float);
    color: color-mix(in srgb, var(--color-accent) 70%, var(--color-muted));
    transition:
      opacity var(--motion-fast) var(--ease-out),
      scale var(--motion-base) var(--ease-spring);
  }

  .audio-mark[data-muted] .audio-badge {
    color: var(--canvas-quiet, color-mix(in srgb, var(--color-text) 66%, transparent));
  }

  button.audio-mark:is(:hover, :focus-visible) {
    background: var(--row-pressed);
    color: var(--color-text);
  }

  button.audio-mark:is(:hover, :focus-visible) .audio-glyph {
    opacity: 1;
    scale: 1;
  }

  button.audio-mark:is(:hover, :focus-visible) .audio-badge {
    opacity: 0;
    scale: 0.4;
  }

  button.audio-mark:active .audio-glyph {
    scale: 0.88;
    transition-duration: var(--motion-instant);
  }

  button.audio-mark:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 0;
  }

  /* As quiet as the mark beside it: the accent softened toward the title's
     own ink, and no ground of its own until the pointer or focus is on it. */
  .audio-speaker {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 24px;
    block-size: 24px;
    margin-inline-start: max(2px, var(--audio-lead, 0px) - 4px);
    padding: 0;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: color-mix(
      in srgb,
      var(--color-accent) var(--speaker-accent, 70%),
      var(--canvas-quiet, color-mix(in srgb, var(--color-text) 66%, transparent))
    );
    cursor: default;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      scale var(--motion-fast) var(--ease-out);
    animation: audio-speaker-in var(--motion-slow) var(--ease-spring);
  }

  .audio-speaker[data-muted] {
    color: var(--canvas-quiet, color-mix(in srgb, var(--color-text) 66%, transparent));
  }

  .audio-speaker:is(:hover, :focus-visible) {
    background: var(--color-fill-hover);
  }

  .audio-speaker:active {
    scale: 0.88;
  }

  .audio-speaker:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 0;
  }

  @keyframes audio-speaker-in {
    from {
      opacity: 0;
      scale: 0.4;
    }
  }

  /* The corner mark beside an inline speaker waits for a tab too narrow to
     hold the speaker and still have somewhere to press to switch to it. */
  .audio-mark[data-narrow] {
    display: none;
  }

  @container (max-width: 72px) {
    .audio-speaker {
      display: none;
    }

    .audio-mark[data-narrow] {
      display: block;
    }
  }

  @media (forced-colors: active) {
    .audio-badge {
      border: 1px solid CanvasText;
    }
  }
</style>
