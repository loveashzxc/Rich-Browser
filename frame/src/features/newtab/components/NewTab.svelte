<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { FilterHorizontalIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { newTabImage, imageFailed } from "$session/newtab-background.svelte";
  import { tabs } from "$domain/tabs";
  import Icon from "$shared/ui/Icon";
  import { folio } from "$domain/appearance";
  import { preferences } from "$domain/preferences";
  import { tintBrand } from "../lib/tint-brand";
  import { INKS, UNREAD, type Ink } from "../lib/ink";

  let {
    search,
    oncustomize,
    canvas = false,
    byWindow = false,
  }: {
    /** The search portal, hung from the page's top edge or centred. */
    search: Snippet;
    /** Opens this page's settings (the tune at the page's foot). */
    oncustomize?: () => void;
    ontasks?: () => void;
    ontime?: () => void;
    /** The window already wears the Studio colour behind this page. */
    canvas?: boolean;
    /** Centre the group in the window rather than in this page. */
    byWindow?: boolean;
  } = $props();

  let width = $state(0);
  let height = $state(0);
  let incognito = $derived(tabs.profile()?.kind === "incognito");

  let picture = $derived(newTabImage());
  // The browser's own pictures are calm behind the mark, so it stays as quiet
  // as on the plain page; only a picture of the person's own is measured.
  let own = $derived(!!picture && !picture.ready);
  let background = $derived.by(() => {
    const selected = picture;
    return selected
      ? import("./CustomBackground.svelte").catch(() => {
          imageFailed(selected.key);
          return null;
        })
      : null;
  });

  // The portal hangs from the top edge (the approved default); the centred
  // position is the same composition with the identity lifted above it.
  // The choice joins the settings with the appearance editor (stage 6).
  const upper = $derived(preferences.value("ui.newtab-search-position") !== "center");

  // The brand tint follows the window's theme live, so the letter, caption
  // and search mark recolour with it by the same formula.
  let light = $state(untrack(() => document.documentElement.dataset.theme === "light"));
  $effect(() => {
    const observer = new MutationObserver(() => {
      light = document.documentElement.dataset.theme === "light";
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
    return () => observer.disconnect();
  });

  // How far the group moves off the page's own centre. It never comes nearer
  // than 24px to the page's edge, so a narrow window moves it less.
  let windowWidth = $state(0);
  let launch = $state<HTMLElement>();
  let shift = $state(0);
  $effect(() => {
    void upper;
    if (!byWindow || !page || !launch || width <= 0 || windowWidth <= 0) {
      shift = 0;
      return;
    }
    // Where the layout puts the page: while the column slides in, the page
    // is still drawn off to the side of that.
    let left = 0;
    for (let part: HTMLElement | null = page; part; part = part.offsetParent as HTMLElement | null)
      left += part.offsetLeft + (part === page ? 0 : part.clientLeft);
    const room = Math.max(0, (page.offsetWidth - launch.offsetWidth) / 2 - 24);
    const wanted = windowWidth / 2 - (left + page.offsetWidth / 2);
    shift = Math.round(Math.min(room, Math.max(-room, wanted)));
  });

  const colors = $derived(folio.current(preferences.value("ui.folio-colors")));
  const tint = $derived(tintBrand({ light, upper, ...colors }));

  // Over a picture of the person's own the mark and name answer to what is
  // really under them, not to the theme.
  let page = $state<HTMLElement>();
  let mark = $state<SVGElement>();
  let caption = $state<HTMLElement>();
  let ink = $state<Ink>(UNREAD);
  let inked = "";
  $effect(() => {
    const selected = picture;
    const loading = background;
    if (
      !selected ||
      selected.ready ||
      !loading ||
      !page ||
      !mark ||
      !caption ||
      width <= 0 ||
      height <= 0
    )
      return;
    const dim = preferences.value("ui.newtab-dim") === "true";
    // Read again when the theme, the field's place or the colours move.
    void [light, upper, shift];
    const wash = { ...colors, alpha: (colors.strength / 100) * 0.85 };
    if (inked !== selected.key) {
      inked = selected.key;
      ink = UNREAD;
    }
    let stale = false;
    void loading.then(async (module) => {
      if (stale || !module) return;
      const copy = module.pictureCopy(selected.profile, selected.digest);
      if (copy.image === undefined) await copy.load;
      if (stale || !page || !mark || !caption) return;
      const origin = page.getBoundingClientRect();
      const at = (element: Element) => {
        const box = element.getBoundingClientRect();
        return { x: box.x - origin.x, y: box.y - origin.y, width: box.width, height: box.height };
      };
      const veil = page.querySelector(".veil");
      ink = module.readInk(copy.image ?? null, {
        width,
        height,
        mark: at(mark),
        caption: at(caption),
        cover: dim
          ? { color: getComputedStyle(page).getPropertyValue("--newtab-image-dim"), alpha: 1 }
          : veil
            ? { color: getComputedStyle(veil).backgroundColor, alpha: 1 }
            : null,
        wash,
      });
    });
    return () => {
      stale = true;
    };
  });
</script>

<svelte:window bind:innerWidth={windowWidth} />

<!--
  The minimal page: the monogram and its name at the composition's centre,
  the search portal hung from the top edge, nothing else moving. The ground
  is the page sheet with the brand's own ellipse of light behind the name;
  a chosen picture replaces the sheet and the veil softens it. No sky, no
  clock, no figures — the page costs one static gradient at rest.
-->
<section
  class="newtab"
  class:wall={!!picture}
  class:canvas
  data-upper={upper}
  bind:this={page}
  data-ink={own ? ink.tone : undefined}
  data-shadow={own && ink.shadow ? "" : undefined}
  data-contrast={own ? `${ink.mark.toFixed(2)} ${ink.caption.toFixed(2)}` : undefined}
  aria-label={m.new_tab()}
  bind:clientWidth={width}
  bind:clientHeight={height}
  style:--newtab-brand={tint.brand}
  style:--newtab-letter={own ? INKS[ink.tone] : tint.letter}
  style:--newtab-caption={own ? INKS[ink.tone] : tint.caption}
  style:--newtab-control={tint.control}
  style:--newtab-wash={tint.wash}
  style:--newtab-amount={tint.amount}
  style:--newtab-shift="{shift}px"
>
  {#if picture && width > 0 && height > 0}
    <div class="wallpaper">
      {#key picture.key}
        {@const selected = picture}
        {#await background then loaded}
          {#if loaded}<loaded.default
              ready={picture.ready}
              profile={picture.profile}
              digest={picture.digest}
              {width}
              {height}
              dim={own && preferences.value("ui.newtab-dim") === "true"}
              onfailure={() => {
                imageFailed(selected.key);
              }}
            />{/if}
        {/await}
      {/key}
    </div>
    {#if own && preferences.value("ui.newtab-dim") !== "true"}<div
        class="veil"
        aria-hidden="true"
      ></div>{/if}
  {/if}

  <div class="launch" bind:this={launch}>{@render search()}</div>

  <div class="identity" aria-hidden="true">
    <svg bind:this={mark} class="letter" viewBox="0 0 124 108" aria-label="R"
      ><path
        fill="currentColor"
        d="M0 0H84C107 0 124 16 124 37C124 56 110 72 88 74L122 108H89L37 55V108H1L15 63Q18 50 32 50H86C103 50 104 24 86 24H22Z"
      /><path class="fold" d="M37 55V108H1L15 63Q18 50 32 50Z" /></svg
    ><span bind:this={caption}>Rich Browser</span>
  </div>

  {#if oncustomize}
    <button type="button" class="tune" onclick={oncustomize}>
      <Icon icon={FilterHorizontalIcon} size={16} /><span>{m.settings_customize_newtab()}</span>
    </button>
  {/if}

  {#if incognito}
    <p class="note">{m.ntp_private()}</p>
  {/if}
</section>

<style>
  .newtab {
    --span: min(710px, 76cqw);

    position: relative;
    block-size: 100%;
    overflow: hidden;
    isolation: isolate;
    container-type: inline-size;
    background: var(--color-page);
  }

  /* The brand's own light behind the composition: one static radial, no
     animation, no blur — it is already drawn when the page is painted. It
     ends inside the page: cut at the top edge it drew a seam against the
     colour that runs on under the tabs. */
  .newtab::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    pointer-events: none;
    background: radial-gradient(
      ellipse 42% 49% at calc(50% + var(--newtab-shift)) 49%,
      color-mix(in srgb, var(--newtab-brand) 40%, transparent),
      transparent
    );
  }

  .newtab[data-upper="false"]::before {
    background: radial-gradient(
      ellipse 42% 42% at calc(50% + var(--newtab-shift)) 42%,
      color-mix(in srgb, var(--newtab-brand) 40%, transparent),
      transparent
    );
  }

  .newtab.wall::before {
    background: transparent;
  }

  .newtab::after {
    content: "";
    position: absolute;
    inset: 0;
    z-index: 0;
    pointer-events: none;
    background: var(--newtab-wash);
    opacity: calc(var(--newtab-amount) * 0.85);
  }

  .newtab.canvas {
    background: transparent;
  }

  .newtab.canvas::after {
    content: none;
  }

  .wallpaper {
    position: absolute;
    inset: 0;
    z-index: -1;
  }

  .veil {
    position: absolute;
    inset: 0;
    pointer-events: none;
    background: color-mix(in srgb, var(--color-page) 26%, transparent);
  }

  /* Above the page's tune, which the list reaches in a short window. */
  .launch {
    position: absolute;
    z-index: 4;
    inset-block-start: 0;
    inset-inline-start: 50%;
    translate: calc(-50% + var(--newtab-shift)) 0;
    inline-size: var(--span);
  }

  /* Centred, the mark, its name and the field are one group in the middle:
     99px of identity, 32px of air and the field's own height. */
  .newtab[data-upper="false"] .launch {
    inset-block-start: calc(50% + (99px + 32px - var(--u) - 22px) / 2);
    inline-size: min(620px, 82cqw);
  }

  .identity {
    position: absolute;
    z-index: 1;
    inset-block-start: 49%;
    inset-inline-start: 50%;
    translate: calc(-50% + var(--newtab-shift)) -50%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 16px;
    white-space: nowrap;
    pointer-events: none;
  }

  .newtab[data-upper="false"] .identity {
    inset-block: auto calc(50% + (32px + var(--u) + 22px - 99px) / 2);
    translate: calc(-50% + var(--newtab-shift)) 0;
    gap: 7px;
  }

  .letter {
    inline-size: 72px;
    block-size: auto;
    color: var(--newtab-letter);
    filter: var(--filter-letter);
    transition: color 0.18s ease;
  }

  .letter .fold {
    fill: color-mix(in srgb, currentcolor 88%, var(--letter-fold-ink));
  }

  /* The caption takes the reference body leading (13px/1.4): 29.4px at this
     size, not the product's own 1.5, so its box — and the block's centre —
     follows the computed Folio measure. */
  .identity span {
    font-size: 21px;
    font-weight: 600;
    letter-spacing: -0.035em;
    line-height: 1.4;
    color: var(--newtab-caption);
    transition: color 0.18s ease;
  }

  /* Over a picture the colour is measured, not faded in; where one ink
     cannot read everywhere, a soft halo of the other tone holds it. */
  .newtab.wall :is(.letter, .identity span) {
    transition: none;
  }

  .newtab[data-ink="light"] {
    --halo: var(--newtab-halo-dark);
  }

  .newtab[data-ink="dark"] {
    --halo: var(--newtab-halo-light);
  }

  .newtab[data-shadow] .letter {
    filter: drop-shadow(0 0 2px var(--halo)) drop-shadow(0 0 10px var(--halo));
  }

  .newtab[data-shadow] .identity span {
    text-shadow:
      0 0 2px var(--halo),
      0 0 4px var(--halo),
      0 0 12px var(--halo);
  }

  .tune {
    position: absolute;
    z-index: 3;
    inset-block-end: 18px;
    inset-inline-end: 20px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    block-size: var(--u);
    min-inline-size: var(--u);
    padding-inline: 13px;
    border: 0;
    border-radius: var(--radius-panel);
    background: color-mix(in srgb, var(--color-raised) 75%, transparent);
    box-shadow: var(--shadow-raised);
    color: var(--color-muted);
    font-size: 12px;
    cursor: default;
    /* stylelint-disable-next-line property-no-vendor-prefix */
    -webkit-user-select: none;
    user-select: none;
    transition:
      background-color 0.14s,
      color 0.14s,
      scale var(--motion-fast) var(--ease-smooth);
  }

  .tune:hover {
    background: var(--color-fill-hover);
    color: var(--color-text);
  }

  .tune:active {
    scale: 0.95;
  }

  .newtab.wall .tune:not(:hover) {
    background: color-mix(in srgb, var(--color-raised) 90%, transparent);
  }

  .note {
    position: absolute;
    z-index: 3;
    inset-inline: 0;
    inset-block-end: 64px;
    margin: 0 auto;
    padding-inline: 24px;
    color: var(--color-faint);
    font-size: var(--text-label);
    line-height: 1.5;
    text-align: center;
    translate: var(--newtab-shift) 0;
  }

  /* Over a picture the sheet's faint ink is too weak for a line that must be read. */
  .newtab.wall .note {
    color: var(--color-text);
  }

  @container (inline-size <= 900px) {
    .newtab {
      --span: 82cqw;
    }
  }

  @media (forced-colors: active) {
    .wallpaper,
    .veil {
      display: none;
    }

    .letter {
      color: CanvasText;
    }

    .identity span {
      color: CanvasText;
      text-shadow: none;
    }
  }
</style>
