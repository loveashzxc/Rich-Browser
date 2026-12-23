<script lang="ts">
  import { Tick02Icon } from "@hugeicons/core-free-icons";
  import { untrack } from "svelte";
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";

  let { folder, ids, onfinish }: { folder?: string; ids?: string[]; onfinish?: () => void } =
    $props();
  let selected = $state<string | null>(null);
  const titles = $derived.by(() => {
    if (!ids) return undefined;
    const names = new Map(tabs.tabs().map((tab) => [tab.id, tab.title]));
    return ids.map((id) => names.get(id) || m.untitled_tab()).join(" · ");
  });
  const kind = $derived(tabs.sidebarNodes().find((node) => node.id === folder)?.kind);
  const name = $derived(
    ids ? m.tab_folder_default_name() : kind?.type === "folder" ? kind.name : "",
  );
  const color = $derived(kind?.type === "folder" ? (kind.appearance?.color ?? null) : null);
  const palette = [
    { id: null, label: m.tab_folder_color_default },
    { id: "red", label: m.tab_folder_color_red },
    { id: "orange", label: m.tab_folder_color_orange },
    { id: "yellow", label: m.tab_folder_color_yellow },
    { id: "green", label: m.tab_folder_color_green },
    { id: "blue", label: m.tab_folder_color_blue },
    { id: "purple", label: m.tab_folder_color_purple },
  ];
  let draft = $state(untrack(() => name));
  let saved = $state(untrack(() => name));
  let invalid = $state(false);
  let renaming = $state(false);
  let failed = $state(false);
  let waiting = $state<Set<string> | null>(null);
  let pending = $derived(renaming || waiting !== null);

  // A deferred command is not proof of creation. Only a new parent containing
  // all submitted tabs in the authoritative projection can settle this editor.
  $effect(() => {
    if (!waiting || !ids) return;
    const nodes = tabs.sidebarNodes();
    const parents = new Map(
      nodes.flatMap((node) =>
        node.kind.type === "tab" ? [[node.kind.tab_id, node.parent_id] as const] : [],
      ),
    );
    const parent = parents.get(ids[0]!);
    if (
      parent &&
      !waiting.has(parent) &&
      ids.every((id) => parents.get(id) === parent) &&
      nodes.some(
        (node) =>
          node.id === parent &&
          node.kind.type === "folder" &&
          node.kind.name === draft.trim() &&
          (node.kind.appearance?.color ?? null) === selected,
      )
    ) {
      waiting = null;
      onfinish?.();
    }
  });
  $effect(() => {
    if (!waiting) return;
    const timer = setTimeout(() => {
      waiting = null;
      failed = true;
    }, 5000);
    return () => clearTimeout(timer);
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const value = draft.trim();
    if (!value) {
      invalid = true;
      return;
    }
    if (pending) return;
    failed = false;
    if (ids) {
      const before = new Set(tabs.sidebarNodes().map((node) => node.id));
      renaming = true;
      try {
        const result = await tabs.changeFolder({
          action: "group",
          tabs: ids,
          name: value,
          color: selected,
        });
        if (result.outcome === "applied") onfinish?.();
        else if (result.outcome === "deferred") waiting = before;
        else failed = true;
      } catch {
        failed = true;
      } finally {
        renaming = false;
      }
      return;
    }
    if (!folder || !name || value === saved) return;
    renaming = true;
    try {
      const result = await tabs.changeFolder({ action: "rename", folder, name: value });
      if (result.outcome === "applied") {
        saved = value;
        draft = value;
      } else invalid = true;
    } catch {
      invalid = true;
    } finally {
      renaming = false;
    }
  }

  async function choose(next: string | null) {
    if (pending) return;
    if (ids) {
      selected = next;
      return;
    }
    if (!folder || !name || next === color) return;
    // A refused change leaves the previous projected color selected.
    // Rust verifies the live folder and the allowlisted color.
    await tabs.changeFolder({ action: "set_color", folder, color: next }).catch(() => {});
  }

  function editKey(event: KeyboardEvent) {
    if (event.key === "Escape" || event.key === "Tab") return;
    event.stopPropagation();
    if (event.key === "Enter" && event.isComposing) event.preventDefault();
  }
</script>

{#if ids || kind?.type === "folder"}
  <div class="folder-editor" class:creating={!!ids} data-menu-editor aria-busy={pending}>
    {#if ids}<strong>{m.tab_folder_default_name()} · {ids.length}</strong><span
        class="draft-titles"
        title={titles}>{titles}</span
      >{/if}
    <form class="folder-name" onsubmit={submit} id={ids ? "folder-draft" : undefined}>
      <input
        type="text"
        data-menu-initial-focus
        aria-label={ids ? m.tab_folder_default_name() : m.tab_folder_rename()}
        aria-invalid={invalid}
        readonly={pending}
        maxlength={256}
        bind:value={draft}
        oninput={() => (invalid = false)}
        onkeydown={editKey}
      />
      {#if !ids}<button
          type="submit"
          class="save-name"
          aria-label={m.space_save()}
          title={m.space_save()}
          disabled={renaming || draft === saved}
        >
          <Icon icon={Tick02Icon} size={15} />
        </button>{/if}
    </form>
    <div class="swatches" role="group" aria-label={m.tab_folder_color()}>
      {#each palette as choice (choice.id)}
        <button
          type="button"
          class="swatch rich-folder-hue"
          data-folder-color={choice.id ?? undefined}
          aria-label={choice.label()}
          disabled={pending}
          aria-pressed={choice.id === (ids ? selected : color)}
          title={choice.label()}
          onclick={() => void choose(choice.id)}
        >
          <span aria-hidden="true"></span>
        </button>
      {/each}
    </div>
    {#if ids}
      {#if failed || invalid}<span role="alert">{m.resource_save_failed()}</span>{/if}
      <div class="draft-actions">
        <button type="button" disabled={pending} onclick={onfinish}>{m.action_cancel()}</button>
        <button type="submit" disabled={pending} form="folder-draft">{m.tab_folder_create()}</button
        >
      </div>
    {/if}
  </div>
{/if}

<style>
  .draft-titles {
    max-inline-size: 240px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-label-secondary);
  }

  .draft-actions {
    display: flex;
    justify-content: space-between;
    gap: 6px;
  }

  .draft-actions button {
    border: 0;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    color: inherit;
    font: inherit;
    padding: 6px 9px;
  }

  .draft-actions button:last-child {
    background: var(--color-accent);
    color: var(--color-on-accent);
    font-weight: 600;
  }

  .draft-actions button:not(:last-child):hover {
    background: var(--row-hover);
  }

  .draft-actions button:last-child:hover {
    background: color-mix(in srgb, var(--color-accent) 88%, var(--color-text));
  }

  [role="alert"] {
    color: var(--color-danger);
    max-inline-size: 240px;
  }

  .folder-editor {
    display: grid;
    flex: none;
    gap: 7px;
    min-inline-size: 198px;
    padding: 3px 4px 7px;
    margin-block-end: 4px;
    border-block-end: 1px solid var(--color-menu-separator);
  }

  .folder-editor.creating {
    inline-size: min(260px, calc(100vw - 48px));
    grid-template-columns: minmax(0, 1fr);
    margin-block-end: 0;
    border-block-end: 0;
  }

  .folder-name {
    display: flex;
    align-items: center;
    gap: 4px;
    padding-inline: 5px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-inset);
    background: var(--color-fill);
  }

  .folder-name:focus-within {
    border-color: var(--color-accent);
  }

  .folder-name:has([aria-invalid="true"]) {
    border-color: var(--color-danger);
  }

  .folder-name input {
    flex: 1;
    min-inline-size: 0;
    inline-size: 0;
    min-block-size: 28px;
    background: transparent;
    border: 0;
    outline: none;
    color: inherit;
    font: inherit;
  }

  .save-name,
  .swatch {
    display: grid;
    place-items: center;
    min-inline-size: 24px;
    min-block-size: 24px;
    padding: 2px;
    color: inherit;
    background: transparent;
    border: 0;
    border-radius: var(--radius-control-compact);
  }

  .save-name:disabled {
    opacity: 0.45;
  }

  .save-name:focus-visible,
  .swatch:focus-visible {
    outline: 1px solid var(--color-accent);
    outline-offset: -1px;
  }

  .save-name:not(:disabled):hover,
  .swatch:hover {
    background: var(--color-fill);
  }

  .swatches {
    display: flex;
    justify-content: space-between;
  }

  .swatch span {
    display: block;
    inline-size: 13px;
    block-size: 13px;
    box-sizing: border-box;
    border: 1px solid var(--color-menu-separator);
    border-radius: 100%;
    background: var(--folder-color, var(--color-text-secondary, var(--color-text)));
  }

  .swatch[aria-pressed="true"] span {
    outline: 1px solid var(--folder-color, currentColor);
    outline-offset: 2px;
  }
</style>
