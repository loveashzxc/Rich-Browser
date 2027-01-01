<script lang="ts" module>
  /** The line drawings for places with nothing in them yet, on a 72 grid. */
  export type DrawingName =
    | "downloads"
    | "bookmarks"
    | "history"
    | "notes"
    | "tasks"
    | "passwords"
    | "extensions"
    | "not-found";
</script>

<script lang="ts">
  let { name, size = 72 }: { name: DrawingName; size?: number } = $props();
</script>

<svg class="drawing" width={size} height={size} viewBox="0 0 72 72" aria-hidden="true">
  {#if name === "downloads"}
    <path
      d="M22 30h-1a4 4 0 0 0-3.8 2.7L10 47v9a4 4 0 0 0 4 4h44a4 4 0 0 0 4-4v-9l-7.2-14.3A4 4 0 0 0 51 30h-1M10 47h14l4 5h16l4-5h14"
    />
    <path d="M15 17l3 3m39-3-3 3" opacity=".58" />
    <g class="accent"><path d="M36 9v30m-10-10 10 10 10-10" /></g>
  {:else if name === "bookmarks"}
    <path d="M36 21Q26 14 12 16v36q13-2 24 5 11-7 24-5V16h-5m-13 2q-3 .8-6 3v36" />
    <path
      d="M8 21H6v36q16-2 27 4h6q11-6 27-4V21h-2M19 26q6-.2 10 2m-10 5q6-.2 10 2"
      opacity=".62"
    />
    <g class="accent"><path d="m43 12 11-2v28l-5.5-4-5.5 6Z" /></g>
  {:else if name === "history"}
    <path d="M12 32a24 24 0 1 1 5 19M5 23l7 10 10-7" />
    <path d="M36 17v3m19 16h-3M36 55v-3M11 40v1m2 4 .5 1" opacity=".65" />
    <g class="accent"><path d="M36 26v11l9 5" /></g>
  {:else if name === "notes"}
    <path
      d="M48 20v-6a4 4 0 0 0-4-4H16a4 4 0 0 0-4 4v44a4 4 0 0 0 4 4h21l11-11v-6M37 62v-8a3 3 0 0 1 3-3h8"
    />
    <path d="M20 21h18m-18 8h12m-12 8h8m-8 8h5" opacity=".68" />
    <g class="accent"
      ><path d="m34 46 2-9 20-20a3 3 0 0 1 4 0l3 3a3 3 0 0 1 0 4L43 44l-9 2Zm2-9 7 7m9-23 7 7" /></g
    >
  {:else if name === "tasks"}
    <path d="M23 15h-5a4 4 0 0 0-4 4v39a4 4 0 0 0 4 4h36a4 4 0 0 0 4-4V19a4 4 0 0 0-4-4h-5" />
    <path d="M25 21v-8h6a5 5 0 0 1 10 0h6v8Zm13 12h11m-11 13h8" />
    <rect x="22" y="43" width="7" height="7" rx="2" opacity=".65" />
    <g class="accent"><path d="m21 32 4 4 8-9" /></g>
  {:else if name === "passwords"}
    <path d="M22 30v-7a14 14 0 0 1 28 0v7m-22 0v-7a8 8 0 0 1 16 0v7" />
    <rect x="15" y="30" width="42" height="32" rx="7" />
    <path d="M8 24l4 2m52-2-4 2" opacity=".58" />
    <g class="accent"><path d="M36 48v5m4-9a4 4 0 1 1-8 0 4 4 0 1 1 8 0Z" /></g>
  {:else if name === "extensions"}
    <path
      d="M27 18H16a3 3 0 0 0-3 3v11a1.5 1.5 0 0 0 2.3 1.3 7 7 0 1 1 0 11.4A1.5 1.5 0 0 0 13 46v11a3 3 0 0 0 3 3h11a1.5 1.5 0 0 0 1.3-2.3 7 7 0 1 1 11.4 0A1.5 1.5 0 0 0 41 60h11a3 3 0 0 0 3-3V46a1.5 1.5 0 0 1 2.3-1.3 7 7 0 1 0 0-11.4A1.5 1.5 0 0 1 55 32V21a3 3 0 0 0-3-3H41"
    />
    <g class="accent"
      ><path d="M27 18a1.5 1.5 0 0 0 1.3-2.3 7 7 0 1 1 11.4 0A1.5 1.5 0 0 0 41 18" /></g
    >
  {:else if name === "not-found"}
    <path d="M39 54 28 49 9 56V20l19-7 16 7 17-7v18M28 13v11m0 14v11m16-29v6" />
    <path d="M19 39q6-14 17-6" stroke-dasharray="1.7 3.8" /><circle cx="18" cy="41" r="2.1" />
    <path d="M13 10l2 3m4-6 1 3" opacity=".55" />
    <g class="accent"
      ><circle cx="48" cy="43" r="11" /><path d="m56 51 10 10M43 43q.3-4.1 4.7-5" /></g
    >
  {/if}
</svg>

<style>
  .drawing {
    flex: none;
    fill: none;
    stroke: var(--color-label-secondary);
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
  }

  .accent {
    stroke: var(--color-drawing);
  }

  @media (forced-colors: active) {
    .drawing,
    .accent {
      stroke: CanvasText;
    }
  }
</style>
