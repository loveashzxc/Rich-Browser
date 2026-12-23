<script lang="ts">
  /** The rows of a menu, whatever panel they stand on. */
  import { DropdownMenu } from "bits-ui";
  import { ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import Icon from "../Icon/Icon.svelte";
  import FavIcon from "../FavIcon/FavIcon.svelte";
  import Mark from "./Mark.svelte";
  import MenuFold from "./MenuFold.svelte";
  import MenuStep from "./MenuStep.svelte";
  import type { MenuEntry } from "./entries";

  let {
    entries,
    onselect,
    nested = "beside",
    material,
    contentClass = "",
  }: {
    entries: MenuEntry[];
    onselect: (id: string) => void;
    /** Where a submenu opens: in a panel beside its row, or under the row in
     *  the same panel, for a menu that has only one rectangle to stand on. */
    nested?: "beside" | "within";
    /** The parent panel's surface, carried to the panels beside it. */
    material?: "opaque";
    contentClass?: string;
  } = $props();

  // A menu that can express a choice keeps the mark column on every row, so
  // the labels do not step sideways as the choice moves.
  const choosing = (list: MenuEntry[]) =>
    list.some((entry) => entry.kind === "item" && "checked" in entry);

  /** Colours stand in a row, so the keys that go along a row walk them too. */
  function alongSwatches(event: KeyboardEvent) {
    const ahead = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    const from = event.target instanceof Element ? event.target.closest(".ui-menu-swatch") : null;
    if (!ahead || !from) return;
    const next = ahead > 0 ? from.nextElementSibling : from.previousElementSibling;
    event.preventDefault();
    event.stopPropagation();
    if (next instanceof HTMLElement) next.focus();
  }
</script>

{#snippet lead(entry: Extract<MenuEntry, { kind: "item" | "submenu" }>)}
  {#if "image" in entry && entry.image}
    <span class="ui-menu-icon" aria-hidden="true"
      ><img src={entry.image} width="16" height="16" alt="" draggable="false" /></span
    >
  {:else if "site" in entry && entry.site}
    <span class="ui-menu-icon" aria-hidden="true"
      ><FavIcon
        image={entry.site.image}
        tone={entry.site.tone}
        size={16}
        lit
        fallback={entry.icon}
      /></span
    >
  {:else if entry.icon}
    <span class="ui-menu-icon" aria-hidden="true"><Icon icon={entry.icon} size={15} /></span>
  {/if}
{/snippet}

{#snippet list(items: MenuEntry[])}
  {@const choice = choosing(items)}
  {#each items as entry, index (index)}
    {#if entry.kind === "separator"}
      <DropdownMenu.Separator class="ui-menu-separator" />
    {:else if entry.kind === "heading"}
      <div class="ui-menu-heading" role="presentation">{entry.label}</div>
    {:else if entry.kind === "swatches"}
      <DropdownMenu.RadioGroup
        class="ui-menu-swatches"
        aria-label={entry.label}
        value={entry.choices.find((choice) => choice.checked)?.id ?? ""}
        onkeydown={alongSwatches}
      >
        {#each entry.choices as choice (choice.id)}
          <DropdownMenu.RadioItem
            class="ui-menu-swatch"
            value={choice.id}
            textValue={choice.label}
            aria-label={choice.label}
            title={choice.label}
            onSelect={() => onselect(choice.id)}
            ><FavIcon image={choice.image} size={16} lit /></DropdownMenu.RadioItem
          >
        {/each}
      </DropdownMenu.RadioGroup>
    {:else if entry.kind === "submenu" && nested === "within"}
      <MenuFold label={entry.label}>
        {#snippet head()}{@render lead(entry)}{entry.label}{/snippet}
        {@render list(entry.entries)}
      </MenuFold>
    {:else if entry.kind === "submenu"}
      <DropdownMenu.Sub>
        <DropdownMenu.SubTrigger class="ui-menu-item">
          {@render lead(entry)}
          {entry.label}
          <span class="ui-menu-chevron" aria-hidden="true"
            ><Icon icon={ArrowRight01Icon} size={12} strokeWidth={2} /></span
          >
        </DropdownMenu.SubTrigger>
        <!-- Out of the parent's scroller, which would clip it to a scrollbar. -->
        <DropdownMenu.Portal>
          <DropdownMenu.SubContent
            data-menu-material={material}
            class={`${contentClass} ui-menu-sub`}
            sideOffset={4}
            collisionPadding={10}
          >
            <MenuStep dir="up" />
            {@render list(entry.entries)}
            <MenuStep dir="down" />
          </DropdownMenu.SubContent>
        </DropdownMenu.Portal>
      </DropdownMenu.Sub>
    {:else}
      {@const Item = "checked" in entry ? DropdownMenu.CheckboxItem : DropdownMenu.Item}
      <Item
        {..."checked" in entry ? { checked: entry.checked === true } : {}}
        class="ui-menu-item"
        textValue={entry.label}
        disabled={entry.disabled}
        data-danger={entry.danger || undefined}
        onSelect={() => onselect(entry.id)}
      >
        {@render lead(entry)}
        {entry.label}
        {#if entry.hint}<span class="ui-menu-hint" aria-hidden="true">{entry.hint}</span>{/if}
        {#if choice}<Mark on={entry.checked === true} />{/if}
      </Item>
    {/if}
  {/each}
{/snippet}

{@render list(entries)}
