<script lang="ts">
  import { DropdownMenu } from "bits-ui";
  import type { Snippet } from "svelte";
  import MenuRows from "./MenuRows.svelte";
  import MenuStep from "./MenuStep.svelte";
  import "./popover.css";
  import { menuMaterialFor } from "./material";
  import { layoutAnchor } from "./anchor";
  import type { MenuEntry } from "./entries";
  let {
    label,
    entries,
    trigger,
    triggerClass = "",
    contentClass = "",
    side = "bottom",
    align = "start",
    returnFocus,
    onselect,
    onopenchange,
    open = $bindable(false),
  }: {
    label: string;
    entries: MenuEntry[];
    trigger: Snippet;
    triggerClass?: string;
    /** Added to the floating panel, for a surface that needs its own material. */
    contentClass?: string;
    side?: "top" | "bottom" | "left" | "right";
    align?: "start" | "center" | "end";
    /** Asked as the menu closes; false leaves focus where the chosen action put
     *  it, such as a field the action opened, instead of back on the trigger. */
    returnFocus?: () => boolean;
    onselect: (id: string) => void;
    onopenchange?: (open: boolean) => void;
    open?: boolean;
  } = $props();
  let triggerElement = $state<HTMLButtonElement | null>(null);
  let material = $state<"opaque" | undefined>();
  let contentClasses = $derived(["ui-menu ui-menu-scroll", contentClass].filter(Boolean).join(" "));
</script>

<DropdownMenu.Root
  bind:open
  onOpenChange={(open) => {
    if (open) material = menuMaterialFor(triggerElement);
    onopenchange?.(open);
  }}
>
  <DropdownMenu.Trigger bind:ref={triggerElement} class={triggerClass} aria-label={label}>
    {@render trigger()}
  </DropdownMenu.Trigger>
  <DropdownMenu.Portal>
    <DropdownMenu.Content
      data-menu-material={material}
      class={contentClasses}
      {side}
      {align}
      customAnchor={layoutAnchor(triggerElement)}
      sideOffset={6}
      collisionPadding={10}
      onCloseAutoFocus={(event) => {
        if (returnFocus && !returnFocus()) event.preventDefault();
      }}
    >
      <MenuStep dir="up" />
      <MenuRows {entries} {onselect} {material} contentClass={contentClasses} />
      <MenuStep dir="down" />
    </DropdownMenu.Content>
  </DropdownMenu.Portal>
</DropdownMenu.Root>
