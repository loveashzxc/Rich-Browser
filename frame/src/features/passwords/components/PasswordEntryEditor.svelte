<script module lang="ts">
  export type EntryActions = {
    labels: {
      edit: string;
      remove: string;
      confirm: string;
      generate: string;
      replacement: string;
      save: string;
      cancel: string;
      failed: string;
      unchanged: string;
      generated: string;
    };
    generate: (scope: string, id: string) => Promise<string | null>;
    update: (
      scope: string,
      id: string,
      note: string,
      replacement: string | null,
    ) => Promise<string | null>;
    /** Both say why nothing changed, or `null` once it has. */
    remove: (scope: string, id: string) => Promise<string | null>;
  };
</script>

<script lang="ts">
  import { tick } from "svelte";
  let {
    scope,
    entry,
    actions,
    noteLabel,
    onstart,
  }: {
    scope: string;
    entry: { id: string; origin: string; username: string; note?: string };
    actions: EntryActions;
    noteLabel: string;
    onstart: () => void;
  } = $props();
  const labels = $derived(actions.labels);
  let mode = $state<"view" | "edit" | "remove">("view");
  let note = $state("");
  let replacement = $state("");
  let generated = $state(false);
  let failed = $state<string | null>(null);
  let pending = $state<"generate" | "write" | null>(null);
  let sequence = 0;
  let editButton = $state<HTMLButtonElement>();
  let removeButton = $state<HTMLButtonElement>();
  let cancelButton = $state<HTMLButtonElement>();
  let field = $state<HTMLTextAreaElement>();
  let active = true;
  const bytes = (value: string) => new TextEncoder().encode(value).length;
  const valid = $derived(
    bytes(note) <= 4096 &&
      bytes(replacement) <= 2048 &&
      (replacement.length > 0 || note !== (entry.note ?? "")),
  );

  function clear() {
    sequence++;
    replacement = "";
    note = "";
    generated = false;
    pending = null;
    failed = null;
  }
  $effect(() => () => {
    active = false;
    sequence++;
    replacement = "";
    note = "";
  });

  async function begin(next: "edit" | "remove") {
    onstart();
    clear();
    mode = next;
    note = entry.note ?? "";
    await tick();
    if (active && mode === next) (next === "edit" ? field : cancelButton)?.focus();
  }

  async function close() {
    if (pending === "write" || mode === "view") return;
    const deleting = mode === "remove";
    clear();
    mode = "view";
    await tick();
    if (active) (deleting ? removeButton : editButton)?.focus();
  }

  async function generate() {
    if (pending || mode !== "edit") return;
    const request = ++sequence;
    pending = "generate";
    failed = null;
    try {
      const result = await actions.generate(scope, entry.id);
      if (request !== sequence || !active) return;
      if (!result || bytes(result) > 2048) {
        failed = labels.failed;
        return;
      }
      replacement = result;
      generated = true;
    } catch {
      if (request === sequence) failed = labels.failed;
    } finally {
      if (request === sequence) pending = null;
    }
  }

  async function commit() {
    if (pending || mode === "view" || (mode === "edit" && !valid)) return;
    const request = ++sequence;
    pending = "write";
    failed = null;
    try {
      const refused = await (mode === "remove"
        ? actions.remove(scope, entry.id)
        : actions.update(scope, entry.id, note, replacement || null));
      if (request !== sequence || !active) return;
      pending = null;
      if (refused === null) await close();
      else failed = refused;
    } catch {
      if (request === sequence) {
        pending = null;
        failed = labels.failed;
      }
    }
  }

  function escape(event: KeyboardEvent) {
    if (mode === "view" || event.key !== "Escape" || event.isComposing || event.defaultPrevented)
      return;
    event.preventDefault();
    void close();
  }
</script>

<svelte:window onkeydown={escape} />
<div class="editor" data-editing={mode !== "view"} aria-busy={pending !== null}>
  {#if mode === "view"}
    <div class="buttons">
      <button bind:this={editButton} type="button" onclick={() => begin("edit")}
        >{labels.edit}</button
      >
      <button bind:this={removeButton} type="button" class="danger" onclick={() => begin("remove")}
        >{labels.remove}</button
      >
    </div>
  {:else}
    <div class="panel">
      {#if mode === "edit"}
        <label
          >{noteLabel}<textarea
            bind:this={field}
            bind:value={note}
            maxlength="4096"
            rows="3"
            disabled={pending === "write"}></textarea></label
        >
        <label
          >{labels.replacement}
          <input
            type="password"
            maxlength="2048"
            autocomplete="new-password"
            bind:value={replacement}
            oninput={() => (generated = false)}
            disabled={pending !== null}
            placeholder={labels.unchanged}
          />
        </label>
        <button type="button" disabled={pending !== null} onclick={generate}
          >{labels.generate}</button
        >
        {#if generated}<span role="status">{labels.generated}</span>{/if}
      {:else}
        <p>
          <strong>{labels.confirm}</strong><br /><bdi>{entry.origin}</bdi><br /><bdi
            >{entry.username}</bdi
          >
        </p>
      {/if}
      {#if failed}<span role="alert">{failed}</span>{/if}
      <div class="buttons">
        <button
          type="button"
          bind:this={cancelButton}
          disabled={pending === "write"}
          onclick={close}>{labels.cancel}</button
        >
        <button
          type="button"
          class:danger={mode === "remove"}
          class:primary={mode === "edit"}
          disabled={pending !== null || (mode === "edit" && !valid)}
          onclick={commit}
        >
          {mode === "remove" ? labels.remove : labels.save}
        </button>
      </div>
    </div>
  {/if}
</div>

<style>
  .editor {
    margin-block-start: 5px;
    padding-block-start: 12px;
    border-block-start: 1px solid var(--color-menu-separator);
  }

  .panel,
  label {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 7px;
  }

  .panel {
    animation: enter var(--motion-fast) var(--ease-out) backwards;
  }

  @keyframes enter {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }

  label,
  [role="status"] {
    font-size: var(--text-caption);
    color: var(--color-muted);
  }

  textarea,
  input,
  button {
    border: 0;
    border-radius: var(--radius-control);
    padding: 7px 10px;
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    min-inline-size: 0;
  }

  textarea,
  input {
    font-size: var(--text-body);
  }

  textarea {
    resize: vertical;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
    justify-content: flex-end;
  }

  button {
    min-block-size: 32px;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  button:disabled {
    opacity: 0.5;
  }

  button:enabled:hover {
    background: var(--color-fill-active);
  }

  .primary {
    background: var(--color-accent);
    color: var(--color-on-accent);
  }

  .primary:enabled:hover {
    background: var(--color-accent-hover);
  }

  .danger,
  [role="alert"] {
    color: var(--color-danger);
  }

  .danger:enabled:hover {
    background: color-mix(in srgb, var(--color-danger) 14%, transparent);
  }

  :is(input, textarea, button):focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
  }

  p {
    margin: 0;
    line-height: 1.55;
    overflow-wrap: anywhere;
  }
</style>
