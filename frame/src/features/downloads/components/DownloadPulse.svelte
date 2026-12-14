<script lang="ts">
  import { finished, type DownloadSession } from "$domain/downloads";
  let { session }: { session: DownloadSession } = $props();
  const live = $derived(session.entries.filter((e) => !finished(e)));
  const fraction = $derived.by(() => {
    let bytes = 0,
      total = 0;
    for (const e of live) {
      if (!Number(e.total)) return null;
      bytes += Number(e.received);
      total += Number(e.total);
    }
    return total ? Math.min(1, bytes / total) : null;
  });
  let glyph: SVGSVGElement;
  let halo: HTMLSpanElement;
  let previous: Map<string, boolean> | undefined;
  let lastFlight = -Infinity;
  $effect(() => {
    if (!session.hasSnapshot) return;
    const entries = session.entries;
    const old = previous;
    previous = new Map(entries.map((e) => [e.id, finished(e)]));
    if (!old) return;
    const start = live.some((e) => !old.has(e.id));
    const ended = entries.filter((e) => old.get(e.id) === false && finished(e));
    const error = ended.some((e) => e.state === "failed" || e.state === "interrupted");
    const complete = ended.some((e) => e.state === "completed");
    const fly = start && performance.now() - lastFlight > 650;
    if (!fly && !error && !complete) return;
    const reduce =
      document.documentElement.dataset.reduceMotion === "true" ||
      matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (fly) {
      lastFlight = performance.now();
      if (!reduce)
        glyph.animate(
          [
            { transform: "translate(-84px, 16px) scale(.75)", opacity: 0 },
            { transform: "translate(-48px, -9px) scale(1.05)", opacity: 1, offset: 0.43 },
            { transform: "translate(0,0) scale(.58)", opacity: 0 },
          ],
          { duration: 420, easing: "cubic-bezier(.22,.7,.25,1)" },
        );
    }
    halo.getAnimations().forEach((a) => a.cancel());
    halo.style.background = error ? "var(--color-danger)" : "var(--color-accent)";
    halo.animate([{ opacity: 0.34 }, { opacity: 0 }], {
      duration: reduce ? 180 : 520,
      delay: fly && !reduce ? 300 : 0,
    });
  });
</script>

<span aria-hidden="true" bind:this={halo}></span>
<svg aria-hidden="true" bind:this={glyph} width="18" height="18" viewBox="0 0 18 18">
  <path fill="var(--color-accent)" d="M3 3Q3 1 5 1H10L15 6V15Q15 17 13 17H5Q3 17 3 15Z" />
  <path fill="none" stroke="var(--color-page)" stroke-width="1.5" d="M9 6V13M6 10L9 13L12 10" />
</svg>
{#if live.length}
  <i aria-hidden="true" style:width={fraction === null ? "6px" : Math.max(3, 22 * fraction) + "px"}
  ></i>
  {#if live.length > 1}<b>{Math.min(99, live.length)}</b>{/if}
{/if}

<style>
  span,
  svg,
  i,
  b {
    position: absolute;
    pointer-events: none;
  }

  span,
  svg {
    opacity: 0;
    border-radius: inherit;
    inset: 0;
    margin: auto;
  }

  svg {
    z-index: 1;
  }

  i,
  b {
    background: var(--color-accent);
    border-radius: var(--radius-inset);
  }

  i {
    bottom: 2px;
    height: 2px;
  }

  b {
    top: -1px;
    right: -2px;
    font: 600 10px/13px system-ui;
    min-width: 13px;
    color: var(--color-page);
  }
</style>
