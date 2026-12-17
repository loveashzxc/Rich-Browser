<script lang="ts">
  import { Folder01Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import { tick, untrack } from "svelte";
  import { tabs } from "$domain/tabs";
  import { uiCommands } from "$domain/ui-commands";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  let {
    name,
    id,
    count,
    compact = false,
    iconOnly = false,
    depth,
    expanded = true,
    editable = true,
    ontoggle,
    motionKey,
    class: className = "",
  }: {
    motionKey?: string;
    name: string;
    id?: string;
    count?: number;
    compact?: boolean;
    iconOnly?: boolean;
    depth: number;
    expanded?: boolean;
    editable?: boolean;
    ontoggle?: () => void;
    class?: string;
  } = $props();

  const displayName = $derived(!expanded && count !== undefined ? `${name} · ${count}` : name);
  let editing = $state(false);
  let draft = $state("");
  let saving = $state(false);
  let invalid = $state(false);
  let field = $state<HTMLInputElement>();
  let row = $state<HTMLButtonElement>();
  let seen = untrack(() => uiCommands.uiCommand().seq);

  async function beginRename() {
    if (!editable || id === undefined || editing) return;
    draft = name;
    invalid = false;
    editing = true;
    await tick();
    field?.focus();
    field?.select();
  }

  $effect(() => {
    const command = uiCommands.uiCommand();
    if (command.seq === seen) return;
    seen = command.seq;
    if (command.id === "tab.folder.rename:" + id) {
      untrack(() => void beginRename());
    }
  });

  async function endRename() {
    editing = false;
    await tick();
    row?.focus();
  }

  function folderMenu(event: MouseEvent) {
    if (id === undefined || !editable) return;
    event.preventDefault();
    event.stopPropagation();
    tabs.openFolderMenu(id, event.clientX, event.clientY);
  }

  function handleFolderKey(event: KeyboardEvent) {
    if (event.key !== "F2" || !editable) return;
    event.preventDefault();
    event.stopPropagation();
    void beginRename();
  }

  async function submitRename() {
    if (id === undefined || saving) return;
    const value = draft.trim();
    if (!value) {
      invalid = true;
      return;
    }
    if (value === name) {
      await endRename();
      return;
    }
    saving = true;
    try {
      const result = await tabs.changeFolder({ action: "rename", folder: id, name: value });
      if (result.outcome === "applied") await endRename();
      else invalid = true;
    } finally {
      saving = false;
    }
  }

  function editKey(event: KeyboardEvent) {
    if (event.isComposing || (event.key !== "Escape" && event.key !== "Enter")) return;
    event.preventDefault();
    event.stopPropagation();
    if (saving) return;
    if (event.key === "Escape") void endRename();
    else void submitRename();
  }
</script>

<li class={className} data-motion-key={motionKey}>
  {#if editing}
    <input
      bind:this={field}
      bind:value={draft}
      aria-label={m.tab_folder_rename()}
      aria-invalid={invalid}
      type="text"
      maxlength={256}
      readonly={saving}
      class={["folder-row", "rename-field", compact && "compact", iconOnly && "rail-editor"]}
      onkeydown={editKey}
      oninput={() => (invalid = false)}
    />
  {:else}
    <button
      bind:this={row}
      type="button"
      class={iconOnly ? "rail-item" : ["folder-row", compact && "compact"]}
      data-tab-folder-id={id}
      style:padding-inline-start={iconOnly ? undefined : `${8 + Math.min(depth, 8) * 13}px`}
      aria-expanded={expanded}
      title={iconOnly ? displayName : undefined}
      aria-label={iconOnly ? displayName : undefined}
      onclick={ontoggle}
      oncontextmenu={folderMenu}
      onkeydown={handleFolderKey}
      ><Icon icon={Folder01Icon} size={15} />
      {#if !iconOnly}
        <span>{displayName}</span>
        <span class="folder-chevron" data-expanded={expanded}
          ><Icon icon={ArrowRight01Icon} size={12} /></span
        >
      {/if}
    </button>
  {/if}
</li>

<style>
  .rename-field {
    box-sizing: border-box;
    min-width: 0;
    padding-inline: 8px;
    background: var(--color-fill);
    color: var(--color-text);
  }

  .rename-field[aria-invalid="true"] {
    outline: 1px solid var(--color-accent);
  }

  .rail-editor {
    inline-size: var(--row-sidebar);
    padding-inline: 3px;
  }

  .compact {
    height: var(--u, 32px);
    gap: 6px;
  }
</style>
