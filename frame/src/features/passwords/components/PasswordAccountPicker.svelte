<script lang="ts">
  import {
    ArrowRight01Icon,
    Cancel01Icon,
    LinkSquare02Icon,
    UserCircleIcon,
  } from "@hugeicons/core-free-icons";
  import Key01Icon from "@hugeicons/core-free-icons/Key01Icon";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";

  type PickerState = "loading" | "ready" | "unavailable";
  type DisplayAccount = { id: string; origin: string; username: string };
  type PickerLabels = {
    title: string;
    close: string;
    caption: (origin: string) => string;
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

  // Display only; a future qualified native caller must independently verify
  // a live exact document and the user's choice. The picker never reads or
  // transfers secrets and is not connected to a browser page or a vault.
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

  const id = $props.id();
  const titleId = id + "-title";
  const captionId = id + "-caption";

  function pressed(event: KeyboardEvent) {
    if (
      event.isComposing ||
      event.defaultPrevented ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    )
      return;
    if (event.key !== "Escape") {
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
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    onclose();
  }
</script>

<div
  class="account-picker"
  role="dialog"
  tabindex="-1"
  aria-labelledby={titleId}
  onkeydown={pressed}
>
  <header class="picker-header">
    <span class="picker-mark" aria-hidden="true"><Icon icon={Key01Icon} size={16} /></span>
    <h2 id={titleId}>{labels.title}</h2>
    <IconButton icon={Cancel01Icon} label={labels.close} size={15} onclick={onclose} />
  </header>

  {#if status === "ready" && origin !== null}
    <p id={captionId}>{labels.caption(origin)}</p>
    {#if eligible.length > 0}
      <ul class="accounts" aria-describedby={captionId}>
        {#each eligible as account (account.id)}
          <li>
            <button
              type="button"
              class="account"
              disabled={chosen === accounts || !account.id}
              onclick={() => choose(account)}
            >
              <Icon icon={UserCircleIcon} size={16} />
              <span>{account.username}</span>
              <Icon icon={ArrowRight01Icon} size={14} />
            </button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="empty" role="status">{labels.empty}</p>
    {/if}
  {:else}
    <p class="empty" role="status">{status === "loading" ? labels.loading : labels.unavailable}</p>
  {/if}

  <footer>
    <button class="manage" type="button" onclick={onmanage}>
      <Icon icon={LinkSquare02Icon} size={15} />
      {labels.manage}
    </button>
  </footer>
</div>

<style>
  .account-picker {
    display: grid;
    gap: 8px;
    inline-size: min(100%, 364px);
    padding: 11px 14px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-menu);
    background: var(--color-float);
    box-shadow: var(--shadow-raised);
    transform-origin: center top;
    animation: unfold var(--motion-page) var(--ease-emphasized) backwards;
    color: var(--color-text);
    font-size: var(--text-body);
  }

  .picker-header {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .picker-header h2 {
    min-inline-size: 0;
    overflow-wrap: anywhere;
    flex: 1;
    margin: 0;
    font: inherit;
    font-weight: 650;
  }

  .picker-mark {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 32px;
    block-size: 32px;
    border-radius: var(--radius-control);
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }

  p {
    margin: 0;
    line-height: 1.4;
    overflow-wrap: anywhere;
  }

  .empty {
    padding-block: 5px;
  }

  .accounts {
    display: grid;
    gap: 3px;
    margin: 0;
    max-block-size: min(45vh, 320px);
    overflow-y: auto;
    padding: 5px 0 0;
    border-block-start: 1px solid var(--color-menu-separator);
    list-style: none;
  }

  .account,
  .manage {
    display: flex;
    align-items: center;
    gap: 8px;
    min-block-size: 38px;
    padding-inline: 10px;
    transition: background-color var(--motion-fast) var(--ease-out);
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: inherit;
    font: inherit;
  }

  .account {
    inline-size: 100%;
    text-align: start;
  }

  .account span {
    flex: 1;
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }

  .account:disabled {
    opacity: 0.6;
  }

  .account:where(:enabled):hover {
    background: var(--color-fill);
  }

  .account:focus-visible {
    background: var(--color-accent-soft);
  }

  .manage {
    color: var(--color-accent);
  }

  .manage:hover {
    background: var(--color-fill);
  }

  .account:focus-visible,
  .manage:focus-visible {
    outline: 1px solid var(--color-accent);
    outline-offset: -1px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
  }

  @keyframes unfold {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }
</style>
