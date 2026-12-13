<script lang="ts">
  import type { Snippet } from "svelte";
  import type { IconSvgElement } from "@hugeicons/svelte";
  import Icon from "$shared/ui/Icon";
  import { Cancel01Icon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import "../tools.css";

  let {
    icon,
    title,
    onclose,
    children,
  }: {
    icon: IconSvgElement;
    title: string;
    onclose: () => void;
    children?: Snippet;
  } = $props();
</script>

<!-- The approved aside heading: glyph in the key colour, name, direct close. -->
<div class="folio-head">
  <span class="shared-tool-icon"><Icon {icon} size={20} /></span><b>{title}</b><button
    type="button"
    class="shared-tool-close"
    aria-label={m.tool_close()}
    onclick={onclose}><Icon icon={Cancel01Icon} size={16} /></button
  >
</div>
{@render children?.()}
