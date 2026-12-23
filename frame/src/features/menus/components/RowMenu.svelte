<script lang="ts">
  /** Draws the menu a row of chrome's own lists asked for. */
  import { onDestroy, untrack } from "svelte";
  import { chromeMenu } from "$domain/chrome-menu";
  import { pageMenu } from "$domain/page-menu";
  import * as rowMenu from "$session/row-menu.svelte";
  import * as m from "$shared/i18n/messages";
  import { borrowFocus, type Borrowed } from "$shared/lib/borrow-focus";
  import MenuHost from "./MenuHost.svelte";

  let borrowed: Borrowed | null = null;
  const giveBack = (back: boolean) => {
    borrowed?.end(back);
    borrowed = null;
  };

  $effect.pre(() => {
    if (rowMenu.current())
      untrack(() => {
        borrowed ??= borrowFocus((element) => element.closest(".ui-menu-point") !== null);
        for (const other of [pageMenu, chromeMenu]) {
          const menu = other.current();
          if (menu) other.close(menu.request, true);
        }
      });
    else untrack(() => giveBack(true));
  });
  onDestroy(() => {
    giveBack(false);
    rowMenu.close();
  });

  // One menu at a time, and none once native says the page was scrolled.
  $effect(() => {
    if (chromeMenu.current() || pageMenu.current()) untrack(() => rowMenu.close());
  });
  const before = chromeMenu.sweeps();
  $effect(() => {
    if (chromeMenu.sweeps() !== before) untrack(() => rowMenu.close());
  });
</script>

<MenuHost
  label={m.chrome_menu_label()}
  shown={rowMenu.current()}
  entries={(menu) => menu.entries}
  onselect={(menu, id) => {
    giveBack(true);
    rowMenu.close(menu.request);
    menu.onselect(id);
  }}
  onclose={(menu, refocus) => {
    if (rowMenu.current()?.request !== menu.request) return;
    giveBack(refocus);
    rowMenu.close(menu.request);
  }}
  onfail={() => rowMenu.close()}
/>
