<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { keymap } from "$domain/keymap";
  import { pageMenu } from "$domain/page-menu";
  import * as m from "$shared/i18n/messages";
  import { acceleratorKeys } from "$shared/lib/accelerator";
  import { pageEntries } from "../lib/page-entries";
  import MenuHost from "./MenuHost.svelte";

  function shortcut(...ids: string[]): string | undefined {
    for (const id of ids) {
      const keys = keymap.all().find((entry) => entry.id === id)?.accelerator;
      if (keys) return acceleratorKeys(keys, false).join("+");
    }
    return undefined;
  }

  onMount(() => {
    void pageMenu.init().catch(() => pageMenu.dispose());
  });
  onDestroy(() => pageMenu.dispose());
</script>

<!-- A menu that cannot be drawn gives pages the engine's own back. -->
<MenuHost
  label={m.page_menu_label()}
  shown={pageMenu.current()}
  entries={(menu) => pageEntries(menu.items, shortcut)}
  onselect={(menu, id) => pageMenu.choose(menu.request, Number(id))}
  onclose={(menu, refocus) => pageMenu.close(menu.request, refocus)}
  onfail={() => pageMenu.dispose()}
/>
