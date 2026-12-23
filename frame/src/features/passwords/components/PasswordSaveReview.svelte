<script lang="ts">
  import { Shield01Icon, Tick02Icon } from "@hugeicons/core-free-icons";
  import SquareLock02Icon from "@hugeicons/core-free-icons/SquareLock02Icon";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import PasswordCard from "./PasswordCard.svelte";
  import SiteIcon from "./SiteIcon.svelte";

  type Review =
    | { kind: "save"; ticket: string; origin: string; username: string }
    | {
        kind: "update";
        ticket: string;
        origin: string;
        accounts: readonly { id: string; username: string }[];
      };
  type Labels = {
    saveTitle: string;
    updateTitle: string;
    save: string;
    update: string;
    cancel: string;
    close: string;
    account: string;
    username: string;
    password: string;
    replacement: string;
    local: string;
  };

  let {
    review,
    labels,
    onconfirm,
    oncancel,
  }: {
    review: Review;
    labels: Labels;
    onconfirm: (ticket: string, accountId: string | null) => void;
    oncancel: () => void;
  } = $props();

  // The password never comes here: the dots stand for one native has sealed.
  // Native, not the view, decides whether the ticket still permits saving.
  const instance = $props.id();
  let selected = $state<{ ticket: string; id: string } | null>(null);
  let answered = $state<string | null>(null);
  const target = $derived.by(() => {
    if (review.kind === "save") return null;
    // One account is no choice to make.
    if (review.accounts.length === 1) return review.accounts[0]!.id;
    return selected?.ticket === review.ticket &&
      review.accounts.some((account) => account.id === selected?.id)
      ? selected.id
      : null;
  });
  const canConfirm = $derived(
    review.ticket.length > 0 &&
      answered !== review.ticket &&
      (review.kind === "save" || target !== null),
  );
  const title = $derived(review.kind === "save" ? labels.saveTitle : labels.updateTitle);

  function confirm() {
    if (!canConfirm) return;
    answered = review.ticket;
    onconfirm(review.ticket, target);
  }

  function cancel() {
    if (answered === review.ticket) return;
    answered = review.ticket;
    oncancel();
  }
</script>

<PasswordCard label={title} heading="Rich Browser" close={labels.close} onclose={cancel}>
  <div>
    <h2>{title}</h2>
    <p class="origin"><Icon icon={SquareLock02Icon} size={14} /><span>{review.origin}</span></p>
  </div>
  <div class="box">
    {#if review.kind === "save"}
      <div class="row">
        <SiteIcon origin={review.origin} />
        <div class="text">
          <small>{labels.username}</small>
          <span>{review.username}</span>
        </div>
      </div>
    {:else}
      <fieldset>
        <legend>{labels.account}</legend>
        {#each review.accounts as account (account.id)}
          <label class="row choice">
            <input
              type="radio"
              class="sr-only"
              name={instance + "-account"}
              checked={target === account.id}
              onchange={() => (selected = { ticket: review.ticket, id: account.id })}
            />
            <SiteIcon origin={review.origin} />
            <span class="text"><span>{account.username}</span></span>
            {#if target === account.id}<Icon icon={Tick02Icon} size={15} />{/if}
          </label>
        {/each}
      </fieldset>
    {/if}
    <div class="secret">
      <small>{review.kind === "save" ? labels.password : labels.replacement}</small>
      <span aria-hidden="true">••••••••••••</span>
    </div>
  </div>
  <p class="local"><Icon icon={Shield01Icon} size={15} /><span>{labels.local}</span></p>
  <footer>
    <Button variant="ghost" disabled={answered === review.ticket} onclick={cancel}
      >{labels.cancel}</Button
    >
    <Button variant="primary" disabled={!canConfirm} onclick={confirm}
      >{review.kind === "save" ? labels.save : labels.update}</Button
    >
  </footer>
</PasswordCard>

<style>
  h2,
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  h2 {
    font-size: var(--text-title);
    font-weight: 650;
    line-height: 1.3;
  }

  .origin,
  .local {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .origin span,
  .local span {
    min-inline-size: 0;
  }

  .origin {
    margin-block-start: 4px;
  }

  :is(.origin, .local) > :global(svg) {
    flex: none;
    color: var(--color-success);
  }

  .box {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
    padding: 10px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-row);
    background: var(--color-fill);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-inline-size: 0;
  }

  .text {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }

  .text > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  small,
  legend {
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  fieldset {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 2px;
    min-inline-size: 0;
    max-block-size: min(40vh, 280px);
    margin: 0;
    padding: 0;
    overflow-y: auto;
    border: 0;
  }

  legend {
    padding: 0 0 6px;
  }

  .choice {
    position: relative;
    min-block-size: 44px;
    padding: 5px 8px;
    border-radius: var(--radius-row);
    cursor: pointer;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .choice:hover {
    background: var(--color-fill-active);
  }

  .choice:has(:checked) {
    background: var(--color-accent-soft);
    box-shadow: inset 3px 0 var(--color-accent);
  }

  .choice:has(:focus-visible) {
    outline: 2px solid var(--color-accent);
    outline-offset: -2px;
  }

  .secret {
    display: grid;
    padding-block-start: 8px;
    border-block-start: 1px solid var(--color-menu-separator);
    letter-spacing: 0;
  }

  .secret span {
    letter-spacing: 2px;
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 7px;
  }
</style>
