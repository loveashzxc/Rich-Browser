<script lang="ts">
  import { commands, type ReleaseAction, type ReleaseView } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import { getLocale } from "$shared/i18n/runtime";
  import * as tabLayout from "$session/tab-layout.svelte";

  type Card = ReleaseView & { waiting?: boolean; queued?: boolean; installed?: boolean };
  let { view, menu = false }: { view: Card; menu?: boolean } = $props();
  let open = $state(false);
  let busy = $state(false);
  let refused = $state(false);
  let root = $state<HTMLElement>();
  const owner = {};
  let ready = $derived(view.phase === "ready");
  let running = $derived(view.phase === "downloading" || view.phase === "restarting");
  let failed = $derived(view.phase === "failed" || refused);
  let version = $derived(view.version ?? "");
  let notes = $derived((getLocale() as string) === "ru" ? view.ru : view.en);
  const installed = $derived(view.installed);
  const waiting = $derived(view.waiting && !installed);
  /** The card still speaks of a restart to come. */
  const before = $derived(!installed && !failed && !waiting);

  $effect(() => {
    if (!installed || menu) return;
    const timer = setTimeout(() => void send("later"), 8000);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (root) tabLayout.showRequestPanel(owner, root);
    return () => {
      if (!menu) tabLayout.hidePanel(owner);
    };
  });

  async function send(action: ReleaseAction) {
    if (busy) return;
    busy = true;
    try {
      refused = !(await commands.releaseUpdate(action));
    } catch {
      refused = true;
    } finally {
      busy = false;
    }
  }
</script>

{#if menu}
  <button
    type="button"
    class="ui-menu-item"
    role="menuitem"
    disabled={busy}
    onclick={() => void send("show")}
  >
    <span class="ui-menu-icon"
      ><svg
        aria-hidden="true"
        width="16"
        height="16"
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        stroke-width="1.5"
        stroke-linecap="round"
        stroke-linejoin="round"><path d="M8 2.5v8M4.8 7.4 8 10.6l3.2-3.2M3 13.5h10" /></svg
      ></span
    >
    {version ? m.release_menu({ version }) : m.release_check()}
  </button>
{:else}
  <section bind:this={root} data-surface class="upd" aria-label={m.settings_check_updates()}>
    <div class="lead" aria-live="polite">
      <header>
        <span class="logo">
          <svg width="21" viewBox="0 0 124 108" aria-hidden="true"
            ><path
              fill="currentColor"
              d="M0 0H84C107 0 124 16 124 37C124 56 110 72 88 74L122 108H89L37 55V108H1L15 63Q18 50 32 50H86C103 50 104 24 86 24H22Z"
            /></svg
          >
        </span>
        <div>
          <h2>
            {installed
              ? m.release_installed({ version })
              : failed
                ? m.release_failed()
                : ready
                  ? m.release_ready()
                  : view.phase === "downloading"
                    ? m.download_receiving()
                    : view.phase === "restarting"
                      ? m.release_running()
                      : m.release_available({ version })}
          </h2>
          <p>
            {installed
              ? m.release_back()
              : failed
                ? m.release_help()
                : waiting
                  ? m.release_wait()
                  : ready
                    ? m.release_warning()
                    : m.release_detail()}
          </p>
          {#if before && !ready}<p class="private">{m.release_private()}</p>{/if}
        </div>
      </header>
      {#if before && ready}
        <p class="private band">
          <svg width="18" height="18" aria-hidden="true" viewBox="0 0 18 18"
            ><circle cx="9" cy="9" r="7.2" /><path d="M9 5.5v4.2M9 12.4v.1" /></svg
          ><span>{m.release_private()}</span>
        </p>
      {/if}
    </div>
    {#if running}
      <progress
        max="100"
        value={view.phase === "downloading" ? view.progress : undefined}
        aria-label={m.download_receiving()}
      ></progress>
    {:else if !failed && !waiting && notes.length}
      {#if !installed}
        <button class="more" type="button" aria-expanded={open} onclick={() => (open = !open)}>
          {m.release_news()}
          <svg aria-hidden="true" width="14" height="14" viewBox="0 0 16 16"
            ><path d="m4 6 4 4 4-4" stroke="currentColor" stroke-width="1.5" fill="none" /></svg
          >
        </button>
      {/if}
      {#if open || installed}
        <ul>
          {#each notes as note, i (i)}
            <li>
              <svg width="18" height="18" aria-hidden="true" viewBox="0 0 18 18"
                ><path d="m3 9 4 4 8-8" stroke="currentColor" stroke-width="1.6" fill="none" /></svg
              ><span>{note}</span>
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
    {#if installed}
      <div class="btns">
        <button type="button" class="act main" disabled={busy} onclick={() => void send("later")}
          >{m.release_ok()}</button
        >
      </div>
    {:else if view.phase !== "restarting"}
      <div class="btns">
        {#if !running}
          <button
            type="button"
            class="act main"
            disabled={busy || view.queued}
            onclick={() =>
              void send(refused ? "show" : ready ? "restart" : version ? "download" : "check")}
          >
            {failed
              ? m.panel_retry()
              : waiting
                ? ready
                  ? m.release_after_restart()
                  : m.release_after()
                : ready
                  ? m.release_restart()
                  : m.page_password_update()}
          </button>
        {/if}
        <button type="button" class="act" disabled={busy} onclick={() => void send("later")}
          >{m.vault_ask_later()}</button
        >
      </div>
    {/if}
  </section>
{/if}

<style>
  .upd {
    position: fixed;
    z-index: 40;
    right: 16px;
    bottom: 16px;
    display: grid;
    gap: 14px;
    width: min(344px, 100% - 32px);
    max-height: calc(100% - 32px);
    padding: 16px;
    overflow: auto;
    border-radius: var(--radius-release);
    background: var(--color-float);
    box-shadow:
      var(--shadow-raised),
      inset 0 0 0 1px var(--color-menu-separator);
    color: var(--color-text);
    font-size: var(--text-body);
    line-height: 1.45;
    overflow-wrap: anywhere;
  }

  .upd:global([data-covered]) {
    visibility: hidden;
  }

  header,
  .btns,
  .more {
    display: flex;
    align-items: center;
  }

  header {
    gap: 12px;
  }

  .lead {
    display: grid;
    gap: 10px;
  }

  .logo {
    display: grid;
    flex: none;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: var(--radius-release-inset);
    background: var(--release-mark);
    color: var(--release-ink);
  }

  h2 {
    font-size: 15px;
    font-weight: 600;
    letter-spacing: -0.01em;
    line-height: 1.3;
  }

  p {
    color: var(--color-muted);
  }

  .private {
    color: var(--color-text);
    font-weight: 600;
  }

  .band {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    padding: 8px 10px;
    border-radius: var(--radius-release-inset);
    background: var(--color-accent-soft);
  }

  .band svg {
    flex: none;
    margin-top: 1px;
    fill: none;
    stroke: var(--color-accent-text);
    stroke-width: 1.6;
    stroke-linecap: round;
  }

  .more {
    justify-self: start;
    gap: 6px;
    min-height: 28px;
    margin: -6px 0;
    color: var(--color-accent-text);
    font-weight: 600;
  }

  .more:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }

  ul {
    display: grid;
    gap: 8px;
    padding: 12px 14px;
    border-radius: var(--radius-release-inset);
    background: var(--row-active);
  }

  li {
    display: grid;
    grid-template-columns: 18px 1fr;
    gap: 9px;
  }

  li svg {
    margin-top: 1px;
    color: var(--color-accent-text);
  }

  .more[aria-expanded="true"] svg {
    rotate: 180deg;
  }

  progress {
    width: 100%;
    height: 6px;
    overflow: hidden;
    border-radius: 3px;
    accent-color: var(--color-accent);
  }

  .btns {
    gap: 8px;
    align-items: stretch;
  }

  .act {
    min-height: 36px;
    padding: 0 16px;
    border-radius: var(--radius-control);
    background: var(--row-active);
    box-shadow: inset 0 0 0 1px var(--color-border);
    font-weight: 600;
  }

  .act:hover {
    background: var(--row-hover);
  }

  .act:active {
    scale: 0.98;
  }

  .act.main {
    flex: 1;
    background: var(--color-text);
    color: var(--color-float);
    box-shadow: none;
  }

  .act.main:hover {
    background: color-mix(in srgb, var(--color-text) 86%, var(--color-float));
  }

  @media (prefers-reduced-motion: no-preference) {
    .upd {
      animation: appear var(--motion-page) var(--ease-emphasized);
    }

    .more svg {
      transition: rotate var(--motion-base);
    }

    @keyframes appear {
      from {
        opacity: 0;
        translate: 0 10px;
      }
    }
  }
</style>
