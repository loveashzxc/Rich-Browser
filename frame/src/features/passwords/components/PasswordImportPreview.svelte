<script lang="ts">
  import { Download04Icon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";

  type PreviewState =
    | { kind: "idle" }
    | { kind: "refused" }
    | { kind: "unavailable" }
    | { kind: "done"; count: number }
    | {
        kind: "preview";
        fileName: string;
        ticket: string;
        add: number;
        duplicate: number;
        invalid: number;
      };
  type Labels = {
    title: string;
    select: string;
    cancel: string;
    importCount: (count: number) => string;
    added: string;
    duplicates: string;
    badRows: string;
    privateNote: string;
    fileHint: string;
    refused: string;
    unavailable: string;
    complete: (count: number) => string;
    deleteManually: string;
  };

  let {
    state: preview,
    labels,
    onselect,
    oncancel,
    oncommit,
  }: {
    state: PreviewState;
    labels: Labels;
    onselect: () => void;
    oncancel: () => void;
    oncommit: (ticket: string) => void;
  } = $props();

  // Deliberately only numbers and an opaque ticket cross this view boundary.
  // This component does not pick or read, store, or delete files; its current
  // consumers are synthetic fixtures.
  let sentTicket = $state<string | null>(null);
  const canCommit = $derived(
    preview.kind === "preview" &&
      [preview.add, preview.duplicate, preview.invalid].every(
        (count) => Number.isSafeInteger(count) && count >= 0,
      ) &&
      preview.add > 0 &&
      preview.ticket.length > 0 &&
      preview.ticket !== sentTicket,
  );

  function cancel() {
    if (preview.kind !== "preview" || sentTicket === preview.ticket) return;
    sentTicket = preview.ticket;
    oncancel();
  }

  function commit() {
    if (!canCommit || preview.kind !== "preview") return;
    sentTicket = preview.ticket;
    oncommit(preview.ticket);
  }
</script>

<section class="import-view">
  <header>
    <h2>{labels.title}</h2>
    <p>{labels.fileHint}</p>
  </header>

  <div class="import-card">
    {#if preview.kind === "preview"}
      <p class="filename">{preview.fileName}</p>
      <ul class="counts">
        <li><b>{preview.add}</b><span>{labels.added}</span></li>
        <li><b>{preview.duplicate}</b><span>{labels.duplicates}</span></li>
        <li><b>{preview.invalid}</b><span>{labels.badRows}</span></li>
      </ul>
      <p class="note">{labels.privateNote}</p>
      <footer>
        <button
          type="button"
          class="action"
          disabled={sentTicket === preview.ticket}
          onclick={cancel}>{labels.cancel}</button
        >
        <button type="button" class="action primary" disabled={!canCommit} onclick={commit}>
          <Icon icon={Download04Icon} size={15} />
          {labels.importCount(preview.add)}
        </button>
      </footer>
    {:else if preview.kind === "done"}
      <p role="status">{labels.complete(preview.count)}</p>
      <p class="note">{labels.deleteManually}</p>
    {:else if preview.kind === "unavailable"}
      <p role="status">{labels.unavailable}</p>
    {:else}
      {#if preview.kind === "refused"}<p role="alert">{labels.refused}</p>{/if}
      <footer>
        <button type="button" class="action primary" onclick={onselect}>{labels.select}</button>
      </footer>
    {/if}
  </div>
</section>

<style>
  .import-view {
    display: grid;
    gap: 12px;
    inline-size: min(100%, 596px);
    font-size: var(--text-body);
  }

  h2,
  p {
    margin: 0;
  }

  h2 {
    margin-block-end: 4px;
    line-height: 1.15;
  }

  .note,
  header p {
    color: var(--color-muted);
    line-height: 1.4;
  }

  .import-card {
    display: grid;
    gap: 14px;
    padding: 14px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-panel);
    background: var(--color-float);
    animation: preview-in var(--motion-fast) var(--ease-out) backwards;
  }

  @keyframes preview-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }

  .filename {
    font-weight: 650;
    overflow-wrap: anywhere;
  }

  .counts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 116px), 1fr));
    gap: 6px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .counts li {
    display: grid;
    gap: 2px;
    min-inline-size: 0;
    padding: 8px;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .counts li:first-child {
    background: var(--color-accent-soft);
  }

  .counts b {
    font-size: var(--text-title);
    font-variant-numeric: tabular-nums;
  }

  .counts span {
    font-size: var(--text-caption);
    overflow-wrap: anywhere;
  }

  footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: 8px;
  }

  .action {
    display: flex;
    align-items: center;
    gap: 6px;
    min-block-size: 32px;
    padding-inline: 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: inherit;
    font: inherit;
  }

  .primary {
    background: var(--color-accent);
    color: var(--color-on-accent);
    border-color: var(--color-menu-separator);
    font-weight: 630;
  }

  .action:disabled {
    opacity: 0.55;
  }

  .action:focus-visible {
    outline: 1px solid var(--color-accent);
    outline-offset: 2px;
  }

  .action:not(:disabled):hover {
    background: var(--color-fill-active);
  }

  .primary:not(:disabled):hover {
    background: var(--color-accent-hover);
  }
</style>
