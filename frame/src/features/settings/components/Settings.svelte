<script lang="ts">
  import LazyView from "$shared/ui/LazyView";
  import { tick, onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { preferences } from "$domain/preferences";
  import {
    categoryOf,
    sections,
    searchSettings,
    shownSections,
    type SettingsSection,
  } from "../lib/settings-model";
  import * as state from "../lib/settings-state.svelte";
  import { loadAccountPage } from "$features/account";
  import NewTabPage from "./sections/NewTabPage.svelte";
  import Icon from "$shared/ui/Icon";
  import { ArrowLeft02Icon, ArrowRight01Icon, Search01Icon } from "@hugeicons/core-free-icons";
  import EmptyState from "$shared/ui/EmptyState";
  import Button from "$shared/ui/Button";
  import type { Snippet } from "svelte";
  let { vault }: { vault?: Snippet<[profile: string]> } = $props();
  const loaders = {
    account: loadAccountPage,
    appearance: () => import("./sections/AppearancePage.svelte"),
    general: () => import("./sections/GeneralPage.svelte"),
    tabs: () => import("./sections/TabsPage.svelte"),
    profiles: () => import("./sections/ProfilesPage.svelte"),
    extensions: () => import("./sections/ExtensionsPage.svelte"),
    search: () => import("./sections/SearchPage.svelte"),
    privacy: () => import("./sections/PrivacyPage.svelte"),
    passwords: () => import("./sections/PasswordsPage.svelte"),
    shortcuts: () => import("./sections/KeyboardPage.svelte"),
    features: () => import("./sections/FeaturesPage.svelte"),
    focus: () => import("./sections/FocusPage.svelte"),
    work: () => import("./sections/WorkPage.svelte"),
    ai: () => import("./sections/AiPage.svelte"),
    skills: () => import("./sections/SkillsPage.svelte"),
    memory: () => import("./sections/MemoryPage.svelte"),
    sites: () => import("./sections/SitesPage.svelte"),
    mcp: () => import("./sections/ConnectionsPage.svelte"),
    performance: () => import("./sections/PerformancePage.svelte"),
    about: () => import("./sections/AboutPage.svelte"),
  };
  // A section this build does not offer opens General instead; one that left
  // with Work and AI opens the Work page, where they come back.
  let offered = $derived(shownSections());
  let current = $derived.by(() => {
    const wanted = sections.find((section) => section.id === state.section());
    return (
      offered.find((section) => section === wanted) ??
      offered.find((section) => wanted && section.id === categoryOf(wanted.id).id) ??
      offered.find((section) => section.id === "general")!
    );
  });
  let category = $derived(categoryOf(current.id));
  let inner = $derived(category.pages.includes(current.id));
  let shown = $derived(inner ? [current.id] : [category.id, ...category.parts]);
  let doors = $derived(
    inner ? [] : offered.filter((section) => category.pages.includes(section.id)),
  );
  let heading = $derived(inner ? current.title() : category.title());
  let results = $derived(searchSettings(state.query()));
  /** Where a result stands, as the sidebar and the back button name it. */
  function place(id: SettingsSection) {
    const home = categoryOf(id);
    return home.pages.includes(id)
      ? `${home.title()} · ${offered.find((section) => section.id === id)?.title()}`
      : home.title();
  }
  let content: HTMLElement;
  let focusedRevision = -1;
  async function focusTarget() {
    const revision = state.selectionRevision();
    if (focusedRevision === revision) return;
    await tick();
    const target = state.highlighted();
    const row = target
      ? [...content.querySelectorAll<HTMLElement>("[data-setting]")].find(
          (element) => element.dataset.setting === target,
        )
      : null;
    if (target && !row) return;
    if (revision !== state.selectionRevision()) return;
    focusedRevision = revision;
    if (row) {
      content
        .querySelectorAll<HTMLElement>("[data-highlighted]")
        .forEach((element) => delete element.dataset.highlighted);
      row.dataset.highlighted = "true";
      row.tabIndex = -1;
      // Scroll inside `content` only: `scrollIntoView` also scrolls
      // `documentElement` when the target stays below center, sliding the
      // Settings sidebar header off the top.
      const bounds = content.getBoundingClientRect();
      const targetBounds = row.getBoundingClientRect();
      content.scrollTop +=
        targetBounds.top - bounds.top - (bounds.height - targetBounds.height) / 2;
      row.focus({ preventScroll: true });
    } else {
      content.scrollTop = 0;
      content.querySelector<HTMLElement>("h1")?.focus({ preventScroll: true });
    }
  }
  $effect(() => {
    state.selectionRevision();
    state.section();
    state.highlighted();
    void focusTarget();
  });
  onMount(() => {
    const observer = new MutationObserver(() => {
      if (state.highlighted()) void focusTarget();
    });
    observer.observe(content, { childList: true, subtree: true });
    return () => observer.disconnect();
  });
</script>

<section class="settings-shell" data-section={current.id} aria-label={m.settings_title()}>
  <div class="settings-content scrolls" bind:this={content}>
    <div class="settings-page">
      {#key state.query() ? "search" : shown[0]}<div class="settings-view">
          <header class="settings-page-heading">
            {#if inner && !state.query()}<div class="settings-back">
                <Button size="compact" variant="ghost" onclick={() => state.select(category.id)}
                  ><Icon icon={ArrowLeft02Icon} size={14} />{category.title()}</Button
                >
              </div>{/if}
            <h1 tabindex="-1">
              {state.query() ? m.settings_search_results() : heading}
            </h1>
          </header>
          {#if preferences.saveFailed()}<div class="settings-feedback" role="alert">
              {m.settings_save_error()}
            </div>{/if}
          {#if state.query()}
            {#if results.length === 0}<EmptyState
                title={m.settings_no_results()}
                description={m.settings_no_results_desc()}
                >{#snippet icon()}<Icon
                    icon={Search01Icon}
                    size={24}
                  />{/snippet}{#snippet action()}<Button onclick={() => state.setQuery("")}
                    >{m.settings_clear_search()}</Button
                  >{/snippet}</EmptyState
              >
            {:else}<div class="settings-results">
                {#each results as result (result.id)}<button
                    type="button"
                    onclick={() => state.select(result.section as SettingsSection, result.target)}
                    ><span
                      ><span class="settings-result-section"
                        >{place(result.section as SettingsSection)}</span
                      ><strong>{result.label()}</strong><small>{result.description()}</small></span
                    ><Icon icon={ArrowRight01Icon} size={16} /></button
                  >{/each}
              </div>{/if}
          {:else}
            {#each shown as id (id)}
              {#if id === "newtab"}<NewTabPage />
              {:else if id === "passwords"}
                <LazyView
                  loader={loaders.passwords}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View {vault} />{/snippet}</LazyView
                >
              {:else}
                <LazyView
                  loader={loaders[id as keyof typeof loaders]}
                  loadingLabel={m.surface_loading()}
                  failureLabel={m.surface_render_failed()}
                  retryLabel={m.surface_retry()}
                  >{#snippet children(View)}<View />{/snippet}</LazyView
                >
              {/if}
            {/each}
            {#if doors.length}<div class="settings-results">
                {#each doors as door (door.id)}<button
                    type="button"
                    onclick={() => state.select(door.id)}
                    ><span><strong>{door.title()}</strong><small>{door.description()}</small></span
                    ><Icon icon={ArrowRight01Icon} size={16} /></button
                  >{/each}
              </div>{/if}
          {/if}
        </div>{/key}
      <span class="sr-only" role="status">{preferences.saving() ? m.settings_saving() : ""}</span>
    </div>
  </div>
</section>

<style>
  .settings-shell {
    height: 100%;
    min-width: 0;
    background: var(--color-page);
    border-radius: 0;
    container-type: size;
  }

  .settings-shell .settings-content {
    padding: 25px 32px;
    height: 100%;
    overflow: auto;
    background: transparent;
    scrollbar-width: thin;
  }

  .settings-content .settings-page {
    padding: 0;
    margin: 0 auto;
    width: 100%;
    max-width: none;
    min-width: 0;
  }

  .settings-page .settings-page-heading {
    padding: 0;
    margin: 0 0 20px;
  }

  .settings-page .settings-page-heading h1 {
    font-size: 21px;
    line-height: 1.2;
    font-weight: 600;
    letter-spacing: -0.035em;
  }

  .settings-back {
    margin: 0 0 6px -8px;
  }

  .settings-page :global(.ui-settings-section) {
    margin: 0 0 20px;
  }

  .settings-page :global(.ui-settings-section > h2) {
    font-size: 14px;
    letter-spacing: -0.035em;
    font-weight: 600;
    padding: 0;
    margin: 0 0 8px;
  }

  .settings-page :global(.ui-settings-group) {
    border-radius: var(--radius-settings-rows);
    background: var(--color-surface);
    box-shadow: inset 0 0 0 1px var(--color-border);
  }

  .settings-page :global(.ui-settings-row) {
    min-height: 56px;
    padding: 10px 15px;
  }

  .settings-page :global(.ui-settings-copy) {
    font-size: 13px;
  }

  @container (max-width:600px) {
    .settings-shell .settings-content {
      padding: 18px 20px;
    }
  }

  @container (max-height:500px) {
    .settings-shell .settings-content {
      padding-block: 18px;
    }

    .settings-page .settings-page-heading {
      margin-bottom: 13px;
    }
  }
</style>
