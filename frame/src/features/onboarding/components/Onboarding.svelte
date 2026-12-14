<script lang="ts">
  import { onMount, tick, type Snippet } from "svelte";
  import { browserImport } from "$domain/browser-import";
  import { tabs } from "$domain/tabs";
  import { defaultBrowser } from "$domain/default-browser";
  import { preferences } from "$domain/preferences";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Select from "$shared/ui/Select";
  import Import from "./steps/Import.svelte";

  let {
    onfinish,
    windowControls,
  }: {
    onfinish: () => Promise<boolean>;
    windowControls?: Snippet;
  } = $props();

  let importing = $state(false);
  let finishing = $state(false);
  let failed = $state(false);
  let heading: HTMLHeadingElement;
  const busy = $derived(
    finishing || preferences.saving() || browserImport.busy() || defaultBrowser.pending(),
  );
  const browser = $derived(defaultBrowser.current());

  onMount(() => {
    heading.focus();
    void defaultBrowser.refresh();
  });

  async function toggleImport() {
    if (busy) return;
    importing = !importing;
    if (importing) void browserImport.detect();
    await tick();
    heading?.focus();
  }

  async function finish() {
    if (busy) return;
    finishing = true;
    failed = false;
    if (tabs.activeTab()?.url) tabs.open();
    if (await onfinish().catch(() => false)) return;
    finishing = false;
    failed = true;
    heading?.focus();
  }

  const rows = $derived([
    {
      key: "ui.language",
      label: m.pref_languages_interface(),
      options: [
        { value: "system", label: m.language_system() },
        { value: "ru", label: "Русский" },
        { value: "en", label: "English" },
      ],
    },
    {
      key: "appearance",
      label: m.settings_theme(),
      options: [
        { value: "system", label: m.theme_system() },
        { value: "light", label: m.theme_light() },
        { value: "dark", label: m.theme_dark() },
      ],
    },
    {
      key: "search.engine",
      label: m.settings_search_engine(),
      options: [
        { value: "google", label: "Google" },
        { value: "duckduckgo", label: "DuckDuckGo" },
        { value: "bing", label: "Bing" },
        { value: "brave", label: "Brave" },
      ],
    },
    {
      key: "ui.tab-layout",
      label: m.pref_tabs_layout(),
      options: [
        { value: "horizontal", label: m.pref_tabs_layout_option_horizontal() },
        { value: "vertical", label: m.pref_tabs_layout_option_vertical() },
      ],
    },
  ] as const);
</script>

<svelte:window onfocus={() => void defaultBrowser.refresh()} />
<div
  class="onboarding"
  role="dialog"
  aria-modal="true"
  aria-labelledby="welcome"
  data-step={importing ? "import" : "welcome"}
>
  <div class="top" data-tauri-drag-region data-native-caption>{@render windowControls?.()}</div>
  <main>
    <svg viewBox="0 0 124 108" width="38" aria-hidden="true">
      <path
        fill="currentColor"
        d="M0 0H84C107 0 124 16 124 37C124 56 110 72 88 74L122 108H89L37 55V108H1L15 63Q18 50 32 50H86C103 50 104 24 86 24H22Z"
      />
      <path fill="var(--color-muted)" d="M37 55V108H1L15 63Q18 50 32 50Z" />
    </svg>
    <h1 id="welcome" tabindex="-1" bind:this={heading}>
      {importing ? m.onb_import_title() : m.onb_label()}
    </h1>
    {#if importing}
      <section inert={finishing}><Import /></section>
    {:else}
      {#each rows as row (row.key)}
        <div class="row">
          <span>{row.label}</span>
          <Select
            label={row.label}
            labelHidden
            disabled={busy}
            value={preferences.value(row.key)}
            options={[...row.options]}
            onchange={(value) => void preferences.set(row.key, value)}
          />
        </div>
      {/each}
      {#if browser?.can_request && !browser.is_default}
        <div class="row">
          <span>{m.settings_default_browser()}</span>
          <Button size="compact" disabled={busy} onclick={() => void defaultBrowser.request()}
            >{m.general_default_action()}</Button
          >
        </div>
      {:else if browser?.is_default}
        <p role="status">{m.general_default_done_title()}</p>
      {/if}
    {/if}
    {#if failed || preferences.saveFailed()}
      <p role="alert">{failed ? m.onb_finish_failed() : m.connections_save_failed()}</p>
    {/if}
    <nav>
      <Button variant="ghost" disabled={busy} onclick={toggleImport}
        >{importing ? m.onb_back() : m.onb_import_action()}</Button
      >
      <Button variant="primary" disabled={busy} onclick={finish}>{m.onb_start()}</Button>
    </nav>
    {#if !importing}<Button variant="ghost" disabled={busy} onclick={finish}>{m.onb_skip()}</Button
      >{/if}
  </main>
</div>

<style>
  .onboarding {
    position: fixed;
    inset: 0;
    overflow: auto;
    display: grid;
    place-items: center;
    padding: 60px 20px 28px;
    background: var(--color-page);
    color: var(--color-text);
  }

  .top {
    position: fixed;
    inset: 0 0 auto;
    height: 44px;
    background: var(--color-page);
    z-index: 1;
  }

  main {
    width: min(100%, 520px);
    padding: clamp(18px, 4vw, 36px);
    border-radius: var(--radius-card);
    background: var(--color-surface);
    box-shadow: var(--shadow-raise);
    text-align: center;
  }

  h1 {
    margin: 14px 0 24px;
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.025em;
  }

  .row,
  nav {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }

  .row {
    padding: 10px 0;
    border-bottom: 1px solid var(--color-border);
    font-size: 13px;
  }

  nav {
    margin: 24px 0 10px;
  }

  section {
    display: grid;
    justify-items: center;
    text-align: start;
  }

  p {
    color: var(--color-muted);
  }

  @media (prefers-reduced-motion: reduce) {
    section :global(*) {
      animation: none;
      transition: none;
    }
  }
</style>
