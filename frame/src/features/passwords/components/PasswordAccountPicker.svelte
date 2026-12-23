<script lang="ts">
  import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import { siteName } from "../lib/site";
  import PasswordCard from "./PasswordCard.svelte";
  import SiteIcon from "./SiteIcon.svelte";

  type PickerState = "loading" | "ready" | "unavailable";
  type DisplayAccount = { id: string; origin: string; username: string; note?: string | null };
  type PickerLabels = {
    title: string;
    close: string;
    empty: string;
    loading: string;
    unavailable: string;
    manage: string;
  };

  let {
    origin,
    accounts,
    status = "unavailable",
    labels,
    onchoose,
    onclose,
    onmanage,
  }: {
    origin: string | null;
    accounts: readonly DisplayAccount[];
    status?: PickerState;
    labels: PickerLabels;
    onchoose: (id: string) => void;
    onclose: () => void;
    onmanage: () => void;
  } = $props();

  // Display only. Native verifies the document and the choice again, and no
  // password ever comes here.
  const eligible = $derived(
    status === "ready" && origin !== null
      ? accounts.filter((account) => account.origin === origin)
      : [],
  );
  let chosen = $state.raw<readonly DisplayAccount[] | null>(null);
  function choose(account: DisplayAccount) {
    if (chosen === accounts || !account.id || !eligible.includes(account)) return;
    chosen = accounts;
    onchoose(account.id);
  }

  function pressed(event: KeyboardEvent) {
    const buttons = Array.from(
      (event.currentTarget as HTMLElement).querySelectorAll<HTMLButtonElement>(".account"),
    );
    const index = buttons.indexOf(event.target as HTMLButtonElement);
    if (index < 0) return;
    const next = new Map([
      ["ArrowDown", index + 1],
      ["ArrowUp", index - 1],
      ["Home", 0],
      ["End", buttons.length - 1],
    ]).get(event.key);
    if (next === undefined) return;
    event.preventDefault();
    event.stopPropagation();
    buttons[(next + buttons.length) % buttons.length]?.focus();
  }
</script>

<PasswordCard
  label={labels.title}
  heading={origin === null ? "Rich Browser" : `Rich Browser · ${siteName(origin)}`}
  close={labels.close}
  {onclose}
  onkeydown={pressed}
>
  {#if status === "ready" && origin !== null && eligible.length > 0}
    <ul class="accounts" aria-label={labels.title}>
      {#each eligible as account (account.id)}
        <li>
          <button
            type="button"
            class="account"
            disabled={chosen === accounts || !account.id}
            onclick={() => choose(account)}
          >
            <SiteIcon origin={account.origin} />
            <span class="text">
              {#if account.note}<b>{account.note}</b>{/if}
              <span class:quiet={account.note}>{account.username}</span>
            </span>
            <Icon icon={ArrowRight01Icon} size={14} />
          </button>
        </li>
      {/each}
    </ul>
  {:else}
    <p role="status">
      {status === "ready"
        ? labels.empty
        : status === "loading"
          ? labels.loading
          : labels.unavailable}
    </p>
  {/if}

  <button class="manage" type="button" onclick={onmanage}>
    {labels.manage}
    <Icon icon={ArrowRight01Icon} size={14} />
  </button>
</PasswordCard>

<style>
  p {
    margin: 0;
    color: var(--color-muted);
    overflow-wrap: anywhere;
  }

  .accounts {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 2px;
    margin: 0;
    padding: 0;
    max-block-size: min(45vh, 320px);
    overflow-y: auto;
    list-style: none;
  }

  .account,
  .manage {
    display: flex;
    align-items: center;
    inline-size: 100%;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .account {
    gap: 10px;
    min-block-size: 48px;
    padding: 6px 8px;
    border-radius: var(--radius-row);
    text-align: start;
  }

  .text {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }

  .text > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .text b {
    font-weight: 620;
  }

  .quiet {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .account:disabled {
    opacity: 0.6;
  }

  .manage {
    justify-content: center;
    gap: 6px;
    min-block-size: 38px;
    border-block-start: 1px solid var(--color-menu-separator);
    border-radius: 0 0 var(--radius-row) var(--radius-row);
    color: var(--color-accent-text);
  }

  .account:where(:enabled):hover,
  .manage:hover {
    background: var(--color-fill);
  }

  :is(.account, .manage):focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: -2px;
  }
</style>
