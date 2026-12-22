<script lang="ts">
  import { Download04Icon, Search01Icon, Shield01Icon, ViewIcon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import PasswordEntryEditor, { type EntryActions } from "./PasswordEntryEditor.svelte";
  import IconButton from "$shared/ui/IconButton";

  type DisplayEntry = {
    id: string;
    origin: string;
    username: string;
    note?: string;
    weak?: boolean;
    reused?: boolean;
  };
  type Labels = {
    title: string;
    summary: string;
    search: string;
    saved: string;
    empty: string;
    unavailable: string;
    origin: string;
    username: string;
    note: string;
    password: string;
    hidden: string;
    show: string;
    proving: string;
    cancelled: string;
    protect: string;
    importLabel: string;
    health: string;
    weak: string;
    reused: string;
  };

  let {
    labels,
    status = "unavailable",
    entries,
    verification = "locked",
    revealed = null,
    onhide,
    onreveal,
    onimport,
    onhealth,
    editor,
  }: {
    labels: Labels;
    status?: "available" | "unavailable";
    entries: readonly DisplayEntry[];
    verification?: "locked" | "verifying" | "cancelled";
    revealed?: { id: string; value: string } | null;
    onhide?: () => void;
    onreveal: (id: string) => void;
    onimport: () => void;
    onhealth: () => void;
    editor?: { scope: string; actions: EntryActions };
  } = $props();

  // Only an explicit native result can be rendered. Never put it in search data.
  let query = $state("");
  let selected = $state<string | null>(null);
  const search = $derived(query.trim().toLowerCase());
  const visible = $derived(
    status === "available"
      ? entries.filter((entry) =>
          [entry.origin, entry.username, entry.note ?? ""].some((text) =>
            text.toLowerCase().includes(search),
          ),
        )
      : [],
  );
  const entry = $derived(visible.find((item) => item.id === selected) ?? visible[0]);

  const showing = $derived(
    status === "available" && entry && revealed?.id === entry.id ? revealed : null,
  );
  $effect(() => {
    if (!showing || !onhide) return;
    const dismiss = onhide;
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") dismiss();
    };
    const hidden = () => {
      if (document.hidden) dismiss();
    };
    const timer = setTimeout(dismiss, 15000);
    window.addEventListener("blur", dismiss);
    window.addEventListener("keydown", key);
    document.addEventListener("visibilitychange", hidden);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("blur", dismiss);
      window.removeEventListener("keydown", key);
      document.removeEventListener("visibilitychange", hidden);
    };
  });

  function request() {
    if (showing) {
      onhide?.();
      return;
    }
    if (status === "available" && verification !== "verifying" && entry) onreveal(entry.id);
  }
</script>

<section class="vault-preview">
  <header class="vault-head">
    <div>
      <h2>{labels.title}</h2>
      <p class="muted">{labels.summary}</p>
    </div>
    {#if status === "available"}
      <div class="actions">
        <button type="button" class="action" onclick={onimport}>
          <Icon icon={Download04Icon} size={15} />{labels.importLabel}
        </button>
        <button type="button" class="action" onclick={onhealth}>
          <Icon icon={Shield01Icon} size={15} />{labels.health}
        </button>
      </div>
    {/if}
  </header>

  {#if status === "unavailable"}
    <p class="muted" role="status">{labels.unavailable}</p>
  {:else}
    <label class="search">
      <Icon icon={Search01Icon} size={15} />
      <input
        type="search"
        aria-label={labels.search}
        placeholder={labels.search}
        maxlength="4096"
        oninput={() => onhide?.()}
        bind:value={query}
      />
    </label>

    <div class="vault-grid">
      <div class="vault-card">
        <h3>{labels.saved} · {visible.length}</h3>
        {#if visible.length === 0}
          <p class="muted" role="status">{labels.empty}</p>
        {:else}
          <ul class="entries">
            {#each visible as item (item.id)}
              <li>
                <button
                  type="button"
                  class="account"
                  class:current={entry?.id === item.id}
                  aria-pressed={entry?.id === item.id}
                  onclick={() => {
                    if (entry?.id !== item.id) onhide?.();
                    selected = item.id;
                  }}
                >
                  <span class="monogram" aria-hidden="true"
                    >{item.origin
                      .replace(/^https:\/\//u, "")
                      .slice(0, 1)
                      .toUpperCase()}</span
                  >
                  <span class="account-text"><b>{item.origin}</b><span>{item.username}</span></span>
                  {#if item.weak}<span class="warning">{labels.weak}</span>{/if}
                  {#if item.reused}<span class="warning">{labels.reused}</span>{/if}
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      {#if entry}
        {#key entry.id}
          <div class="vault-card detail">
            <h3>{entry.origin}</h3>
            <dl>
              <dt>{labels.username}</dt>
              <dd>{entry.username}</dd>
              <dt>{labels.password}</dt>
              <dd class="password">
                {#if showing}
                  <output aria-label={labels.password} dir="ltr">{showing.value}</output>
                {:else}
                  <output aria-label={labels.hidden}
                    ><span aria-hidden="true">••••••••••••</span></output
                  >
                {/if}
                <IconButton
                  icon={ViewIcon}
                  label={showing ? labels.hidden : labels.show}
                  buttonSize={25}
                  size={15}
                  disabled={verification === "verifying"}
                  onclick={request}
                />
              </dd>
              <dt>{labels.note}</dt>
              <dd class="entry-note">{entry.note ?? ""}</dd>
            </dl>
            <p class="muted" role="status">
              {verification === "cancelled"
                ? labels.cancelled
                : verification === "verifying"
                  ? labels.proving
                  : labels.protect}
            </p>
            {#if editor}
              {#key entry}
                <PasswordEntryEditor
                  scope={editor.scope}
                  actions={editor.actions}
                  {entry}
                  noteLabel={labels.note}
                  onstart={() => onhide?.()}
                />
              {/key}
            {/if}
          </div>
        {/key}
      {/if}
    </div>
  {/if}
</section>

<style>
  .vault-preview {
    display: grid;
    gap: 12px;
    inline-size: min(100%, 754px);
    margin-inline: auto;
    padding: 14px;
    font-size: var(--text-body);
  }

  .vault-head,
  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: flex-start;
    gap: 7px;
  }

  h2,
  h3,
  p {
    margin: 0;
  }

  h2 {
    font-size: var(--text-title);
    font-weight: 650;
    line-height: 1.3;
    margin-block-end: 4px;
  }

  h3 {
    font-weight: 620;
    margin-block-end: 8px;
  }

  .muted,
  dt {
    color: var(--color-muted);
  }

  .muted {
    line-height: 1.4;
  }

  .search,
  .action {
    display: flex;
    align-items: center;
    gap: 7px;
    min-block-size: 32px;
    padding-inline: 9px;
    border: 0;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: inherit;
    font: inherit;
  }

  .action {
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .action:hover,
  .search:focus-within {
    background: var(--color-accent-soft);
  }

  .search input {
    flex: 1;
    min-inline-size: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: inherit;
    font: inherit;
  }

  .vault-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 292px), 1fr));
    align-items: start;
    gap: 12px;
  }

  .vault-card {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    overflow-wrap: anywhere;
    align-content: start;
    min-inline-size: 0;
    padding: 11px 12px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-panel);
    background: var(--color-float);
  }

  .entries {
    display: grid;
    gap: 3px;
    max-block-size: min(58vh, 640px);
    overflow-y: auto;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .account {
    display: flex;
    align-items: center;
    justify-content: flex-start;
    flex-wrap: wrap;
    gap: 5px;
    inline-size: 100%;
    min-block-size: 48px;
    transition: background-color var(--motion-fast) var(--ease-out);
    padding: 5px 7px;
    border: 1px solid transparent;
    border-radius: var(--radius-row);
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: start;
  }

  .account:hover {
    background: var(--color-fill);
  }

  .account.current {
    border-color: var(--color-menu-separator);
    background: var(--color-accent-soft);
    box-shadow: inset 3px 0 var(--color-accent);
  }

  .detail {
    animation: show-detail var(--motion-page) var(--ease-emphasized) backwards;
  }

  @keyframes show-detail {
    from {
      transform: translateX(6px);
      opacity: 0;
    }
  }

  .search:focus-within,
  .action:focus-visible,
  .account:focus-visible {
    outline: 1px solid var(--color-accent);
    outline-offset: -1px;
  }

  .monogram {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 32px;
    block-size: 32px;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    font-weight: 650;
  }

  .current .monogram {
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  .account-text {
    display: grid;
    flex: 1;
    min-inline-size: min(112px, 100%);
    overflow-wrap: anywhere;
  }

  .warning {
    max-inline-size: 100%;
    overflow-wrap: anywhere;
    padding: 2px 6px;
    border-radius: var(--radius-capsule);
    background: var(--color-fill);
    color: var(--color-accent);
    font-size: var(--text-caption);
  }

  dl {
    display: grid;
    gap: 4px;
    margin: 0 0 10px;
  }

  dt {
    font-size: var(--text-caption);
  }

  dd {
    min-block-size: 27px;
    margin: 0 0 5px;
    padding: 4px 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    overflow-wrap: anywhere;
  }

  .password output {
    min-inline-size: 0;
    white-space: pre-wrap;
    user-select: text;
  }

  .password {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .detail:has(:global([data-editing="true"]))
    :is(.entry-note, .password, dt:not(:first-child), .muted) {
    display: none;
  }

  .detail:has(:global([data-editing="true"])) dl {
    margin: 0;
  }

  .entry-note {
    min-block-size: 50px;
    white-space: pre-wrap;
  }
</style>
