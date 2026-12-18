<script lang="ts">
  import { Tick02Icon } from "@hugeicons/core-free-icons";
  import { untrack } from "svelte";
  import { tabs } from "$domain/tabs";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";

  let { folder }: { folder: string } = $props();
  const kind = $derived(tabs.sidebarNodes().find((node) => node.id === folder)?.kind);
  const name = $derived(kind?.type === "folder" ? kind.name : "");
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

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    const value = draft.trim();
    if (!value) {
      invalid = true;
      return;
    }
    if (!name || renaming || value === saved) return;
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
    if (!name || next === color) return;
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

{#if kind?.type === "folder"}
  <div class="folder-editor" data-menu-editor>
    <form class="folder-name" onsubmit={submit}>
      <input
        type="text"
        data-menu-initial-focus
        aria-label={m.tab_folder_rename()}
        aria-invalid={invalid}
        readonly={renaming}
        maxlength={256}
        bind:value={draft}
        oninput={() => (invalid = false)}
        onkeydown={editKey}
      />
      <button
        type="submit"
        class="save-name"
        aria-label={m.space_save()}
        title={m.space_save()}
        disabled={renaming || draft === saved}
      >
        <Icon icon={Tick02Icon} size={15} />
      </button>
    </form>
    <div class="swatches" role="group" aria-label={m.tab_folder_color()}>
      {#each palette as choice (choice.id)}
        <button
          type="button"
          class="swatch rich-folder-hue"
          data-folder-color={choice.id ?? undefined}
          aria-label={choice.label()}
          aria-pressed={choice.id === color}
          title={choice.label()}
          onclick={() => void choose(choice.id)}
        >
          <span aria-hidden="true"></span>
        </button>
      {/each}
    </div>
  </div>
{/if}

<style>
  .folder-editor {
    display: grid;
    flex: none;
    gap: 7px;
    min-inline-size: 198px;
    padding: 3px 4px 7px;
    margin-block-end: 4px;
    border-block-end: 1px solid var(--color-menu-separator);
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
