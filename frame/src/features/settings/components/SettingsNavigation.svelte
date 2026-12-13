<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { surface as browser } from "$domain/surface";
  import * as settings from "../lib/settings-state.svelte";
  import { groups, shownSections } from "../lib/settings-model";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import { Cancel01Icon, Search01Icon } from "@hugeicons/core-free-icons";
  import { untrack } from "svelte";
  import { captureFrom, playTo, type Origin } from "$shared/lib/plate-glide";
  import { IS_MAC } from "$shared/platform";
  import { fullscreen } from "$shared/lib/fullscreen.svelte";

  // The account mirror stays out of the browser's startup graph.
  const first: string[] = [
    "appearance",
    "newtab",
    "tabs",
    "performance",
    "extensions",
    "privacy",
    "language",
  ];
  const primary = $derived(first.flatMap((id) => shownSections().filter((item) => item.id === id)));
  const identity = import("./SettingsIdentity.svelte");

  // The current page's plate travels to the next one, as a tab's does.
  let nav = $state<HTMLElement>();
  let current = $derived(settings.query() ? null : settings.section());
  let shown: string | null | undefined;
  let origin: Origin | null = null;
  const plate = () => nav?.querySelector<HTMLElement>('[data-plate][aria-current="page"]') ?? null;
  $effect.pre(() => {
    const next = current;
    untrack(() => {
      if (shown !== undefined && next !== shown) origin = captureFrom(plate());
    });
  });
  $effect(() => {
    const next = current;
    untrack(() => {
      if (shown !== undefined && next !== shown) playTo(origin, plate());
      origin = null;
      shown = next;
    });
  });
</script>

<nav
  bind:this={nav}
  class="settings-sidebar-navigation"
  data-glide-host
  aria-label={m.settings_title()}
>
  <!-- Its name and the way out share the window's own row, beside the lights
       where the system draws them. -->
  <header class="settings-panel-header" data-lights={(IS_MAC && !fullscreen()) || undefined}>
    <h2>{m.settings_title()}</h2>
    <IconButton
      icon={Cancel01Icon}
      label={m.settings_back()}
      onclick={() => void browser.close()}
    />
  </header>
  <div class="settings-sidebar-search">
    <Icon icon={Search01Icon} size={14} /><input
      type="search"
      aria-label={m.settings_search()}
      placeholder={m.settings_search()}
      value={settings.query()}
      oninput={(e) => settings.setQuery(e.currentTarget.value)}
    />
  </div>
  <div class="settings-navigation-list" data-glide-scroller>
    {#each [{ id: "folio", label: () => "" }, ...groups] as group (group.id)}<div
        class="settings-nav-group"
      >
        {#if group.id !== "folio"}<h2>{group.label()}</h2>{/if}
        {#each group.id === "folio" ? primary : shownSections().filter((item) => item.group === group.id && !first.includes(item.id)) as item (item.id)}<button
            type="button"
            class="settings-nav-item"
            data-plate
            aria-current={settings.section() === item.id && !settings.query() ? "page" : undefined}
            onclick={() => settings.select(item.id)}
            ><Icon icon={item.icon} size={16} /><span>{item.title()}</span></button
          >{/each}
      </div>{/each}
    {#await identity then { default: SettingsIdentity }}<SettingsIdentity />{/await}
  </div>
</nav>

<style>
  nav.settings-sidebar-navigation {
    padding: 16px 11px;
    height: 100%;
    border-right: 1px solid var(--color-border);
    background: var(--color-chrome);
    gap: 0;
  }
  nav .settings-panel-header {
    padding: 0 4px 10px 11px;
    min-height: 0;
    height: auto;
  }
  nav .settings-panel-header h2 {
    font-size: 17px;
    font-weight: 600;
    letter-spacing: -0.035em;
  }
  nav .settings-sidebar-search {
    height: var(--u);
    min-height: var(--u);
    border-radius: 10px;
    margin: 0 2px 16px;
    background: var(--color-surface);
  }
  nav .settings-navigation-list {
    padding: 0;
    overflow: auto;
    scrollbar-width: thin;
  }
  nav .settings-nav-group {
    padding: 0;
    margin: 0 0 14px;
    gap: 2px;
  }
  nav.settings-sidebar-navigation .settings-nav-item {
    height: calc(var(--u) + 6px);
    min-height: calc(var(--u) + 6px);
    padding: 0 11px;
    gap: 9px;
    font-size: 13px;
    border-radius: 11px;
  }
  nav.settings-sidebar-navigation .settings-nav-item[aria-current="page"] {
    background: var(--color-accent-soft);
    color: var(--color-text);
  }
  nav .settings-nav-item[aria-current="page"] :global(svg) {
    color: var(--color-accent);
  }
</style>
