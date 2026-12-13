<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import { accountFoot, accountSession } from "$domain/account";
  import { FilterHorizontalIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import { newTabImage, imageFailed } from "$session/newtab-background.svelte";
  import { tabs } from "$domain/tabs";
  import Icon from "$shared/ui/Icon";
  import { folio } from "$domain/appearance";
  import { preferences } from "$domain/preferences";
  import { tintBrand } from "../lib/tint-brand";
  import NewTabAccount from "./NewTabAccount.svelte";

  let {
    search,
    oncustomize,
    onaccount,
  }: {
    /** The search portal, hung from the page's top edge or centred. */
    search: Snippet;
    /** Opens this page's settings (the tune at the page's foot). */
    oncustomize?: () => void;
    /** Opens the account in Settings, or straight onto buying credits. */
    onaccount?: (intent: "account" | "credits") => void;
    ontasks?: () => void;
    ontime?: () => void;
  } = $props();

  let width = $state(0);
  let height = $state(0);
  let incognito = $derived(tabs.profile()?.kind === "incognito");
  const account = accountFoot({ private: () => incognito });
  let showAccount = $derived(!!onaccount && account.available && account.signedIn);

  let picture = $derived(newTabImage());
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

  const tint = $derived(
    tintBrand({ light, upper, ...folio.current(preferences.value("ui.folio-colors")) }),
  );

  onMount(() => {
    void accountSession.retain();
    return () => accountSession.release();
  });
</script>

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
  data-upper={upper}
  aria-label={m.new_tab()}
  bind:clientWidth={width}
  bind:clientHeight={height}
  style:--newtab-brand={tint.brand}
  style:--newtab-letter={tint.letter}
  style:--newtab-caption={tint.caption}
  style:--newtab-control={tint.control}
  style:--newtab-wash={tint.wash}
  style:--newtab-amount={tint.amount}
>
  {#if picture && width > 0 && height > 0}
    <div class="wallpaper">
      {#key picture.key}
        {@const selected = picture}
        {#await background then loaded}
          {#if loaded}<loaded.default
              profile={picture.profile}
              digest={picture.digest}
              {width}
              {height}
              dim={preferences.value("ui.newtab-dim") === "true"}
              onfailure={() => {
                imageFailed(selected.key);
              }}
            />{/if}
        {/await}
      {/key}
    </div>
    {#if preferences.value("ui.newtab-dim") !== "true"}<div
        class="veil"
        aria-hidden="true"
      ></div>{/if}
  {/if}

  <div class="launch">{@render search()}</div>

  <div class="identity" aria-hidden="true">
    <svg class="letter" viewBox="0 0 124 108" aria-label="R"
      ><path
        fill="currentColor"
        d="M0 0H84C107 0 124 16 124 37C124 56 110 72 88 74L122 108H89L37 55V108H1L15 63Q18 50 32 50H86C103 50 104 24 86 24H22Z"
      /><path class="fold" d="M37 55V108H1L15 63Q18 50 32 50Z" /></svg
    ><span>Rich Browser</span>
  </div>

  {#if showAccount && onaccount}
    <div class="account">
      <NewTabAccount {account} {onaccount} />
    </div>
  {/if}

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
     animation, no blur — it is already drawn when the page is painted. */
  .newtab::before {
    content: "";
    position: absolute;
    inset: 0;
    z-index: -1;
    pointer-events: none;
    background: radial-gradient(
      ellipse 42% 52% at 50% 49%,
      color-mix(in srgb, var(--newtab-brand) 40%, transparent),
      transparent
    );
  }

  .newtab[data-upper="false"]::before {
    background: radial-gradient(
      ellipse 42% 48% at 50% 26%,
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

  .launch {
    position: absolute;
    z-index: 3;
    inset-block-start: 0;
    inset-inline-start: 50%;
    translate: -50% 0;
    inline-size: var(--span);
  }

  .newtab[data-upper="false"] .launch {
    inset-block-start: 46%;
    translate: -50% -50%;
  }

  /* The upper portal's top corners flow into the page: two quarter-discs
     in the portal's own glass colour erase the square corners. */
  .newtab[data-upper="true"] .launch::before,
  .newtab[data-upper="true"] .launch::after {
    content: "";
    position: absolute;
    inset-block-start: 0;
    inline-size: 17px;
    block-size: 17px;
    pointer-events: none;
    background: radial-gradient(
      circle at 0 100%,
      transparent 16px,
      color-mix(in srgb, var(--color-raised) var(--wash-raised), transparent) 17px
    );
  }

  .newtab[data-upper="true"] .launch::before {
    inset-inline-end: 100%;
  }

  .newtab[data-upper="true"] .launch::after {
    inset-inline-start: 100%;
    background: radial-gradient(
      circle at 100% 100%,
      transparent 16px,
      color-mix(in srgb, var(--color-raised) var(--wash-raised), transparent) 17px
    );
  }

  .identity {
    position: absolute;
    z-index: 1;
    inset-block-start: 49%;
    inset-inline-start: 50%;
    translate: -50% -50%;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 16px;
    white-space: nowrap;
    pointer-events: none;
  }

  .newtab[data-upper="false"] .identity {
    inset-block-start: 26%;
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

  .account {
    position: absolute;
    z-index: 3;
    inset-block-start: 14px;
    inset-inline-end: 16px;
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
    }
  }
</style>
