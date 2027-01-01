<script lang="ts">
  import {
    Add01Icon,
    ArrowRight01Icon,
    Copy01Icon,
    Download04Icon,
    Shield01Icon,
    SparklesIcon,
    Tick02Icon,
    Upload04Icon,
    ViewIcon,
  } from "@hugeicons/core-free-icons";
  import Drawing from "$shared/ui/Drawing";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import KeyHint from "$shared/ui/KeyHint";
  import SearchField from "$shared/ui/SearchField";
  import { siteName } from "../lib/site";
  import SiteIcon from "./SiteIcon.svelte";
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
    away: string;
    protect: string;
    copyName: string;
    copied: string;
    copyPassword: string;
    add: string;
    generator: string;
    importLabel: string;
    exportLabel: string;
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
    said = null,
    onhide,
    onreveal,
    oncopyname,
    oncopy,
    onadd,
    ongenerate,
    onimport,
    onexport,
    onhealth,
    editor,
  }: {
    labels: Labels;
    status?: "available" | "unavailable";
    entries: readonly DisplayEntry[];
    verification?: "locked" | "verifying" | "cancelled";
    revealed?: { id: string; value: string } | null;
    /** What came of the last request for this account, in words. */
    said?: string | null;
    onhide?: () => void;
    onreveal: (id: string) => void;
    oncopyname: (username: string) => void;
    oncopy: (id: string) => void;
    onadd: () => void;
    ongenerate: () => void;
    onimport: () => void;
    /** Absent while an export is on its way. */
    onexport?: () => void;
    onhealth: () => void;
    editor?: { scope: string; actions: EntryActions };
  } = $props();

  // Only an explicit native result can be rendered. Never put it in search data.
  let query = $state("");
  let field = $state<HTMLInputElement>();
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

  function find(event: KeyboardEvent) {
    if (!event.ctrlKey || event.altKey || event.shiftKey || event.code !== "KeyK") return;
    event.preventDefault();
    field?.focus();
    field?.select();
  }

  function request() {
    if (showing) {
      onhide?.();
      return;
    }
    if (status === "available" && verification !== "verifying" && entry) onreveal(entry.id);
  }
</script>

<svelte:window onkeydown={find} />
<section class="vault-preview">
  <header class="vault-head">
    <div>
      <h2>{labels.title}</h2>
      <p class="muted">{labels.summary}</p>
    </div>
    {#if status === "available"}
      <div class="actions">
        <Button onclick={onimport}
          ><Icon icon={Download04Icon} size={15} />{labels.importLabel}</Button
        >
        <Button disabled={!onexport || entries.length === 0} onclick={onexport}
          ><Icon icon={Upload04Icon} size={15} />{labels.exportLabel}</Button
        >
        <Button onclick={onadd}><Icon icon={Add01Icon} size={15} />{labels.add}</Button>
        <Button variant="primary" onclick={ongenerate}
          ><Icon icon={SparklesIcon} size={15} />{labels.generator}</Button
        >
      </div>
    {/if}
  </header>

  {#if status === "unavailable"}
    <p class="muted" role="status">{labels.unavailable}</p>
  {:else}
    <div class="search">
      <SearchField
        label={labels.search}
        placeholder={labels.search}
        size="page"
        inputProps={{ maxlength: 4096 }}
        oninput={() => onhide?.()}
        bind:value={query}
        bind:ref={field}
      />
      <span class="keys"><KeyHint keys={["Ctrl", "K"]} /></span>
    </div>

    <div class="vault-grid">
      <div class="vault-list">
        <div class="caption">
          <h3>{labels.saved} · {visible.length}</h3>
          <button type="button" class="check" onclick={onhealth}>
            <Icon icon={Shield01Icon} size={14} />{labels.health}
          </button>
        </div>
        {#if visible.length === 0}
          <div class="nothing">
            {#if entries.length === 0}<Drawing name="passwords" />{/if}
            <p class="muted" role="status">{labels.empty}</p>
          </div>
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
                  <SiteIcon origin={item.origin} size={36} />
                  <span class="account-text"
                    ><b>{siteName(item.origin)}</b><span>{item.username}</span></span
                  >
                  {#if item.weak}<span class="warning">{labels.weak}</span>{/if}
                  {#if item.reused}<span class="warning">{labels.reused}</span>{/if}
                  <span class="end"
                    ><Icon
                      icon={entry?.id === item.id ? Tick02Icon : ArrowRight01Icon}
                      size={14}
                    /></span
                  >
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </div>

      {#if entry}
        {#key entry.id}
          <div class="vault-card detail">
            <div class="detail-head">
              <SiteIcon origin={entry.origin} size={46} />
              <div>
                <h3>{siteName(entry.origin)}</h3>
                <p class="muted">{entry.origin}</p>
              </div>
            </div>
            <dl>
              <dt>{labels.username}</dt>
              <dd class="value">
                <span>{entry.username}</span>
                <IconButton
                  icon={Copy01Icon}
                  label={labels.copyName}
                  buttonSize={28}
                  size={15}
                  onclick={() => oncopyname(entry.username)}
                />
              </dd>
              <dt>{labels.password}</dt>
              <dd class="value password">
                {#if showing}
                  <output aria-label={labels.password} dir="ltr">{showing.value}</output>
                {:else}
                  <output aria-label={labels.hidden}
                    ><span aria-hidden="true">••••••••••••</span></output
                  >
                {/if}
                <IconButton
                  icon={Copy01Icon}
                  label={labels.copyPassword}
                  buttonSize={28}
                  size={15}
                  disabled={verification === "verifying"}
                  onclick={() => oncopy(entry.id)}
                />
                <IconButton
                  icon={ViewIcon}
                  label={showing ? labels.hidden : labels.show}
                  buttonSize={28}
                  size={15}
                  disabled={verification === "verifying"}
                  onclick={request}
                />
              </dd>
              {#if entry.note}
                <dt class="note">{labels.note}</dt>
                <dd class="entry-note">{entry.note}</dd>
              {/if}
            </dl>
            <p class="muted lock">
              <Icon icon={Shield01Icon} size={15} />
              <span role="status"
                >{verification === "verifying"
                  ? labels.proving
                  : (said ??
                    (verification === "cancelled" ? labels.cancelled : labels.protect))}</span
              >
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

  .actions {
    justify-content: flex-start;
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

  .nothing {
    display: grid;
    justify-items: center;
    gap: 12px;
    padding: 24px;
    text-align: center;
  }

  .search {
    position: relative;
  }

  .search :global(input) {
    padding-inline-end: 64px;
  }

  .keys {
    position: absolute;
    inset-block: 0;
    inset-inline-end: 10px;
    display: flex;
    align-items: center;
    pointer-events: none;
  }

  .caption {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 4px 10px;
    margin: 0 4px 8px;
  }

  .caption h3 {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .check {
    display: flex;
    align-items: center;
    gap: 5px;
    min-block-size: 28px;
    padding-inline: 8px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-accent-text);
    font: inherit;
    font-size: var(--text-label);
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .check:hover {
    background: var(--color-accent-soft);
  }

  .vault-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 292px), 1fr));
    align-items: start;
    gap: 12px;
  }

  .vault-list {
    min-inline-size: 0;
  }

  .vault-card {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    overflow-wrap: anywhere;
    align-content: start;
    min-inline-size: 0;
    padding: 16px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-row);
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
    gap: 10px;
    inline-size: 100%;
    min-block-size: 54px;
    transition: background-color var(--motion-fast) var(--ease-out);
    padding: 7px 10px;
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

  :is(.check, .account):focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: -2px;
  }

  .account-text {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }

  .account-text > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .account-text b {
    font-weight: 620;
  }

  .account-text span {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .end {
    flex: none;
    color: var(--color-muted);
  }

  .current .end {
    color: var(--color-accent-text);
  }

  .detail-head {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-block-end: 14px;
  }

  .detail-head > div {
    min-inline-size: 0;
  }

  .detail-head h3 {
    margin: 0;
    font-size: var(--text-title);
    font-weight: 650;
    line-height: 1.25;
  }

  .detail-head p {
    font-size: var(--text-label);
  }

  .warning {
    flex: none;
    padding: 2px 7px;
    border-radius: var(--radius-capsule);
    background: color-mix(in srgb, var(--color-warning) 16%, transparent);
    color: var(--color-warning);
    font-size: var(--text-caption);
  }

  dl {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    margin: 0;
  }

  dt {
    padding-block-start: 10px;
    border-block-start: 1px solid var(--color-menu-separator);
    font-size: var(--text-caption);
  }

  dd {
    min-block-size: 28px;
    margin: 0 0 10px;
    overflow-wrap: anywhere;
  }

  .value {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .value > :first-child {
    flex: 1;
    min-inline-size: 0;
  }

  .lock {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: var(--text-label);
  }

  .lock > :global(svg) {
    flex: none;
    color: var(--color-success);
  }

  .password output {
    white-space: pre-wrap;
    user-select: text;
  }

  .detail:has(:global([data-editing="true"]))
    :is(.entry-note, .password, dt:not(:first-child), .lock) {
    display: none;
  }

  .detail:has(:global([data-editing="true"])) dl {
    margin: 0;
  }

  .entry-note {
    white-space: pre-wrap;
  }
</style>
