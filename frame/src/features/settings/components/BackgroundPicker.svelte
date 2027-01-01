<script lang="ts">
  import { Image02Icon } from "@hugeicons/core-free-icons";
  import { preferences } from "$domain/preferences";
  import { mediaUrl } from "$domain/resources";
  import { tabs } from "$domain/tabs";
  import { backgrounds, thumbnailUrl } from "$shared/backgrounds";
  import * as m from "$shared/i18n/messages";
  import { scene } from "$shared/sky";
  import Icon from "$shared/ui/Icon";

  let { busy, onchoose }: { busy: boolean; onchoose: (value: string) => void } = $props();

  let chosen = $derived(preferences.value("ui.newtab-background"));
  let theme = $derived(scene() === "day" ? "light" : "dark");
  let own = $derived.by(() => {
    const profile = tabs.profile()?.id;
    const digest = preferences.value("ui.newtab-image");
    return (profile && digest && mediaUrl(profile, digest, 320)) || undefined;
  });
  let cards = $derived([
    { id: "sky", name: m.ntp_sky(), picture: undefined as string | undefined },
    ...backgrounds
      .filter(({ id }) => !id.includes("-") || id.endsWith(theme))
      .map(({ id, name }) => ({
        id: id as string,
        name: name(),
        picture: thumbnailUrl(`${id.split("-")[0]}-${theme}`),
      })),
    { id: "image", name: m.ntp_own_image(), picture: own },
  ]);
  /** Chosen, but made for the theme that is not on now. */
  let waiting = $derived(
    cards.some(({ id }) => id === chosen) ? undefined : backgrounds.find(({ id }) => id === chosen),
  );
  let stop = $derived(waiting ? "sky" : chosen);
  let grid: HTMLDivElement;

  // One tab stop. Arrows only move the focus: a choice here is saved at once,
  // and the last card may open a file dialog.
  function key(event: KeyboardEvent) {
    const across = getComputedStyle(grid).gridTemplateColumns.split(" ").length;
    const steps: Record<string, number> = {
      ArrowRight: 1,
      ArrowDown: across,
      ArrowLeft: -1,
      ArrowUp: -across,
    };
    const step = steps[event.key];
    if (step === undefined) return;
    event.preventDefault();
    const radios = [...grid.querySelectorAll<HTMLElement>("[role=radio]")];
    radios[radios.indexOf(document.activeElement as HTMLElement) + step]?.focus();
  }
</script>

<div
  class="gallery"
  role="radiogroup"
  aria-label={m.ntp_background()}
  tabindex="-1"
  bind:this={grid}
  onkeydown={key}
  data-setting="ntp.background"
>
  {#each cards as card (card.id)}
    <button
      type="button"
      role="radio"
      class="card"
      aria-checked={chosen === card.id}
      aria-disabled={busy}
      tabindex={stop === card.id ? 0 : -1}
      onclick={() => {
        if (!busy) onchoose(card.id);
      }}
    >
      <span class="view" aria-hidden="true">
        {#if card.picture}<img src={card.picture} alt="" decoding="async" loading="lazy" />
        {:else if card.id === "image"}<Icon icon={Image02Icon} size={20} />
        {:else}<svg viewBox="0 0 124 108"
            ><path
              fill="currentColor"
              d="M0 0H84C107 0 124 16 124 37C124 56 110 72 88 74L122 108H89L37 55V108H1L15 63Q18 50 32 50H86C103 50 104 24 86 24H22Z"
            /></svg
          >{/if}
      </span>
      <span class="name">{card.name}</span>
    </button>
  {/each}
</div>
{#if waiting}
  <p class="waiting" role="status">
    {waiting.id.endsWith("light")
      ? m.ntp_bg_when_light({ name: waiting.name() })
      : m.ntp_bg_when_dark({ name: waiting.name() })}
  </p>
{/if}

<style>
  .gallery {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(128px, 1fr));
    gap: 14px 12px;
    padding: 18px;
    outline: none;
  }

  .card {
    display: flex;
    flex-direction: column;
    gap: 7px;
    min-width: 0;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--color-label-secondary);
    font: inherit;
    font-size: var(--text-label);
    text-align: center;
    cursor: default;
  }

  .card:focus-visible {
    outline: none;
  }

  .view {
    display: grid;
    place-items: center;
    width: 100%;
    aspect-ratio: 1.6;
    overflow: hidden;
    border-radius: var(--radius-row);
    background: var(--color-page);
    color: var(--color-faint);
    outline: 1px solid var(--color-border);
    outline-offset: -1px;
  }

  .view img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .view svg {
    width: 26px;
  }

  .name {
    overflow-wrap: anywhere;
    line-height: 1.35;
  }

  /* Chosen: a gap in the card's own colour, then the lit ring. */
  .card[aria-checked="true"] .view {
    box-shadow:
      0 0 0 2px var(--color-surface),
      0 0 0 3.5px var(--color-lit);
  }

  .card[aria-checked="true"] .name {
    color: var(--color-text);
  }

  .card:focus-visible .view {
    box-shadow:
      0 0 0 2px var(--color-surface),
      0 0 0 3.5px var(--color-ring);
  }

  .waiting {
    margin: 0;
    padding: 0 18px 16px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.5;
  }

  @media (forced-colors: active) {
    .card[aria-checked="true"] .view {
      outline: 3px solid Highlight;
    }
  }
</style>
