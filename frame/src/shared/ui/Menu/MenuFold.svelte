<script lang="ts">
  /** A submenu that opens under its own row, inside the menu's one panel. */
  import { DropdownMenu } from "bits-ui";
  import type { Snippet } from "svelte";
  import { ArrowDown01Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import Icon from "../Icon/Icon.svelte";

  let { label, head, children }: { label: string; head: Snippet; children: Snippet } = $props();

  let open = $state(false);
  let row = $state<HTMLElement | null>(null);

  function turn(event: KeyboardEvent, next: boolean) {
    if (open === next) return;
    event.preventDefault();
    event.stopPropagation();
    open = next;
    if (!next) row?.focus({ preventScroll: true });
  }
</script>

<DropdownMenu.Item
  bind:ref={row}
  class="ui-menu-item"
  textValue={label}
  aria-haspopup="menu"
  aria-expanded={open}
  closeOnSelect={false}
  onSelect={() => (open = !open)}
  onkeydown={(event) => {
    if (event.key === "ArrowRight") turn(event, true);
    else if (event.key === "ArrowLeft") turn(event, false);
  }}
>
  {@render head()}
  <span class="ui-menu-chevron" aria-hidden="true"
    ><Icon icon={open ? ArrowDown01Icon : ArrowRight01Icon} size={12} strokeWidth={2} /></span
  >
</DropdownMenu.Item>
{#if open}
  <DropdownMenu.Group
    class="ui-menu-fold"
    aria-label={label}
    onkeydown={(event) => {
      if (event.key === "ArrowLeft") turn(event, false);
    }}
  >
    {@render children()}
  </DropdownMenu.Group>
{/if}
