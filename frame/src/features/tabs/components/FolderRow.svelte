<script lang="ts">
  import { Folder01Icon, ArrowRight01Icon } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  let {
    name,
    id,
    count,
    compact = false,
    depth,
    expanded = true,
    ontoggle,
    motionKey,
    class: className = "",
  }: {
    motionKey?: string;
    name: string;
    id?: string;
    count?: number;
    compact?: boolean;
    depth: number;
    expanded?: boolean;
    ontoggle?: () => void;
    class?: string;
  } = $props();
</script>

<li class={className} data-motion-key={motionKey}>
  <button
    type="button"
    class={["folder-row", compact && "compact"]}
    data-tab-folder-id={id}
    style:padding-inline-start={`${8 + Math.min(depth, 8) * 13}px`}
    aria-expanded={expanded}
    onclick={ontoggle}
    ><Icon icon={Folder01Icon} size={15} /><span
      >{name}{#if !expanded && count !== undefined}
        · {count}{/if}</span
    ><span class="folder-chevron" data-expanded={expanded}
      ><Icon icon={ArrowRight01Icon} size={12} /></span
    ></button
  >
</li>

<style>
  .compact {
    height: var(--u, 32px);
    gap: 6px;
  }
</style>
