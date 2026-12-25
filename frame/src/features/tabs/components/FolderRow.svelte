<script lang="ts">
  import { Folder01Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import { tick, untrack } from "svelte";
  import type { FolderAppearanceView } from "$shared/ipc/bindings";
  import { tabs } from "$domain/tabs";
  import { uiCommands } from "$domain/ui-commands";
  import { RowDrag } from "$session/row-drag.svelte";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  let {
    name,
    id,
    cover,
    count,
    appearance,
    compact = false,
    iconOnly = false,
    depth,
    expanded = true,
    editable = true,
    ontoggle,
    motionKey,
    hidden = false,
    room,
    carriable = false,
    class: className = "",
  }: {
    motionKey?: string;
    name: string;
    id?: string;
    cover?: string;
    count?: number;
    appearance?: FolderAppearanceView | null;
    compact?: boolean;
    iconOnly?: boolean;
    depth: number;
    expanded?: boolean;
    editable?: boolean;
    ontoggle?: () => void;
    hidden?: boolean;
    /** How wide its slot in the strip is, given the space. */
    room?: number;
    class?: string;
    /** A folder of open tabs, which can be dragged to another window. */
    carriable?: boolean;
  } = $props();

  const displayName = $derived(!expanded && count !== undefined ? `${name} · ${count}` : name);
  const showTitle = $derived((expanded && !iconOnly) || appearance?.show_title === true);
  // It leaves its window as one; within it the lists keep it where it is.
  const drag = new RowDrag({
    list: () => undefined,
    reorder: () => null,
    folder: () => ({ name, tabs: count ?? 0 }),
    drop: () => {},
  });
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

  $effect(() => {
    const button = row;
    if (!editable || id === undefined || uiCommands.createdFolder() !== id || !button) return;
    if (
      !tabs
        .sidebarNodes()
        .some(
          (node) => node.id === id && node.kind.type === "folder" && node.section !== "favorites",
        )
    )
      return;
    const clipped = button.getBoundingClientRect();
    if (clipped.width <= 0 || !uiCommands.claimCreatedFolder(id)) return;
    // The strip gives a new folder the room its name needs before the editor
    // is anchored to it.
    void tick().then(() => {
      const settled = button.getBoundingClientRect();
      const x = Math.max(
        0,
        Math.min(window.innerWidth - 1, settled.left + Math.min(12, settled.width / 2)),
      );
      const y = Math.max(0, Math.min(window.innerHeight - 1, settled.bottom));
      button.focus({ preventScroll: true });
      tabs.openFolderMenu(id, x, y, true);
    });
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
    if (!editable || id === undefined || event.isComposing) return;
    if (event.key === "F2") {
      event.preventDefault();
      event.stopPropagation();
      void beginRename();
    } else if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      event.preventDefault();
      event.stopPropagation();
      const bounds = row?.getBoundingClientRect();
      if (bounds)
        tabs.openFolderMenu(id, bounds.left + Math.min(12, bounds.width / 2), bounds.bottom);
    }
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

<li
  {hidden}
  class={[className, "rich-folder-hue"]}
  data-cover={cover}
  style:--folder-room={room === undefined ? undefined : `${room}px`}
  data-folder-color={appearance?.color ?? undefined}
  data-motion-key={motionKey}
  data-compact-folder={(compact && !expanded && !showTitle) || undefined}
>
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
      class={[
        iconOnly ? "rail-item folder-in-rail" : "folder-row",
        "group-button",
        "rich-folder-hue",
        compact && "compact",
        !expanded && "group-collapsed",
        iconOnly && showTitle && "group-rail-title",
      ]}
      data-tab-folder-id={id}
      data-folder-color={appearance?.color ?? undefined}
      style:--folder-indent={iconOnly ? undefined : `${Math.min(depth, 8) * 13}px`}
      aria-expanded={expanded}
      title={displayName}
      aria-label={displayName}
      onpointerdown={(event) => {
        if (carriable && id) drag.down(event, id);
      }}
      onpointermove={(event) => drag.move(event)}
      onpointerup={(event) => drag.up(event)}
      onpointercancel={(event) => drag.cancel(event)}
      onclick={() => {
        if (!drag.swallowClick()) ontoggle?.();
      }}
      oncontextmenu={folderMenu}
      onkeydown={handleFolderKey}
    >
      {#if expanded}
        <Icon icon={Folder01Icon} size={15} />
      {:else}
        <span class="group-folded-icon" aria-hidden="true"
          ><Icon icon={ArrowRight01Icon} size={12} /></span
        >
        <span class="group-count" aria-hidden="true">{count ?? 0}</span>
      {/if}
      {#if showTitle}<span class="group-title">{name}</span>{/if}
      {#if expanded && !iconOnly}
        {#if count !== undefined}<span class="group-count" aria-hidden="true">{count}</span>{/if}
        <span class="folder-chevron" data-expanded={expanded}
          ><Icon icon={ArrowRight01Icon} size={12} /></span
        >
      {/if}
    </button>
  {/if}
</li>

<style>
  .group-button {
    --folder-ink: var(--folder-color, var(--color-label-secondary));

    background-color: color-mix(in srgb, var(--folder-ink) 9%, transparent);
    color: var(--color-text);
    font-weight: 500;
  }

  .group-button > :global(svg) {
    color: var(--folder-ink);
  }

  .group-button:hover {
    background-color: color-mix(in srgb, var(--folder-ink) 18%, transparent);
  }

  .group-button.compact {
    gap: 4px;
    padding-inline-end: 5px;
  }

  .group-button.folder-row {
    padding-inline-start: calc(var(--folder-indent, 0) + 8px);
  }

  .group-collapsed.folder-row {
    inline-size: fit-content;
    min-inline-size: 0;
    max-inline-size: 100%;
    margin-inline-start: var(--folder-indent, 0);
    padding-inline: 5px;
    gap: 4px;
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--folder-ink) 25%, transparent);
  }

  .group-count {
    min-inline-size: 1.15em;
    padding-inline: 0.2em;
    border-radius: 999px;
    background: color-mix(in srgb, var(--folder-ink) 16%, transparent);
    color: var(--folder-ink);
    font-size: 0.72rem;
    font-variant-numeric: tabular-nums;
    line-height: 1.15;
  }

  .group-button > .group-folded-icon,
  .group-button > .group-count {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    overflow: visible;
  }

  .folder-in-rail {
    gap: 2px;
  }

  .group-rail-title {
    flex-wrap: wrap;
    row-gap: 0;
  }

  .group-button:global([data-tab-drop-target]) {
    outline: 2px dashed var(--color-accent);
    outline-offset: -2px;
  }

  .group-title {
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .group-rail-title > .group-title {
    inline-size: 100%;
    font-size: 0.6rem;
    line-height: 1;
    text-align: center;
  }

  .rename-field {
    box-sizing: border-box;
    min-width: 0;
    padding-inline: 8px;
    background: var(--color-fill);
    color: var(--color-text);
  }

  .rename-field[aria-invalid="true"] {
    outline: 1px solid var(--color-danger);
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
