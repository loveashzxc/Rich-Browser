<script lang="ts">
  import Key01Icon from "@hugeicons/core-free-icons/Key01Icon";
  import Icon from "$shared/ui/Icon";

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
    account: string;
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

  // A synthetic review carries no password or store. The future native
  // owner, not the view, decides whether the ticket still permits saving.
  const instance = $props.id();
  const titleId = instance + "-title";
  let selected = $state<{ ticket: string; id: string } | null>(null);
  let answered = $state<string | null>(null);
  const target = $derived(
    review.kind === "update" &&
      selected?.ticket === review.ticket &&
      review.accounts.some((account) => account.id === selected?.id)
      ? selected.id
      : null,
  );
  const canConfirm = $derived(
    review.ticket.length > 0 &&
      answered !== review.ticket &&
      (review.kind === "save" || target !== null),
  );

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

  function pressed(event: KeyboardEvent) {
    if (event.key !== "Escape" || event.isComposing || event.defaultPrevented) return;
    event.preventDefault();
    event.stopPropagation();
    cancel();
  }
</script>

<div class="save-review" role="dialog" tabindex="-1" aria-labelledby={titleId} onkeydown={pressed}>
  <header>
    <span class="mark" aria-hidden="true"><Icon icon={Key01Icon} size={16} /></span>
    <h2 id={titleId}>{review.kind === "save" ? labels.saveTitle : labels.updateTitle}</h2>
  </header>
  <p class="origin">{review.origin}</p>
  {#if review.kind === "save"}
    <p class="username">{review.username}</p>
  {:else}
    <fieldset>
      <legend>{labels.account}</legend>
      {#each review.accounts as account (account.id)}
        <label class="choice">
          <input
            type="radio"
            name={instance + "-account"}
            checked={target === account.id}
            onchange={() => (selected = { ticket: review.ticket, id: account.id })}
          />
          <span>{account.username}</span>
        </label>
      {/each}
    </fieldset>
  {/if}
  <p class="muted">{labels.local}</p>
  <footer>
    <button type="button" class="action" disabled={answered === review.ticket} onclick={cancel}>
      {labels.cancel}
    </button>
    <button type="button" class="action primary" disabled={!canConfirm} onclick={confirm}>
      {review.kind === "save" ? labels.save : labels.update}
    </button>
  </footer>
</div>

<style>
  .save-review {
    display: grid;
    gap: 12px;
    inline-size: min(100%, 364px);
    padding: 14px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-menu);
    background: var(--color-float);
    box-shadow: var(--shadow-raised);
    transform-origin: right top;
    animation: unfold var(--motion-page) var(--ease-emphasized) backwards;
    color: var(--color-text);
    font-size: var(--text-body);
  }

  header,
  footer {
    display: flex;
    align-items: center;
    gap: 7px;
  }

  footer {
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  h2,
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  h2 {
    font: inherit;
    font-weight: 650;
  }

  .mark {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 32px;
    block-size: 32px;
    border-radius: var(--radius-control);
    background: var(--color-accent-soft);
    color: var(--color-accent);
  }

  .muted,
  .origin {
    color: var(--color-muted);
  }

  fieldset {
    display: grid;
    gap: 3px;
    min-inline-size: 0;
    margin: 0;
    max-block-size: min(40vh, 300px);
    overflow-y: auto;
    padding: 3px 0 0;
    border: 0;
  }

  legend {
    padding: 0;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .choice,
  .username {
    display: flex;
    align-items: center;
    gap: 6px;
    min-block-size: 30px;
    padding-inline: 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .choice span {
    overflow-wrap: anywhere;
  }

  .choice {
    cursor: pointer;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .choice:hover {
    background: var(--color-fill-active);
  }

  .choice:focus-within {
    outline: 1px solid var(--color-accent);
    outline-offset: -1px;
  }

  .choice:has(:checked) {
    background: var(--color-accent-soft);
    box-shadow: inset 3px 0 var(--color-accent);
  }

  .choice input {
    accent-color: var(--color-accent);
  }

  .action {
    transition: background-color var(--motion-fast) var(--ease-out);
    min-block-size: 32px;
    padding-inline: 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: inherit;
    font: inherit;
  }

  .action:disabled {
    opacity: 0.5;
  }

  .action:focus-visible {
    outline: 1px solid var(--color-accent);
    outline-offset: -1px;
  }

  .action:not(:disabled):hover {
    background: var(--color-accent-soft);
  }

  .primary {
    background: var(--color-accent);
    color: var(--color-on-accent);
    border-color: var(--color-menu-separator);
    font-weight: 630;
  }

  .primary:focus-visible {
    outline-offset: 2px;
  }

  .primary:not(:disabled):hover {
    background: var(--color-accent-hover);
  }

  @keyframes unfold {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }
</style>
