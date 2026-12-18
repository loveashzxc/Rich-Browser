<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { chromeMenu } from "$domain/chrome-menu";
  import { favicons } from "$domain/favicons";
  import * as m from "$shared/i18n/messages";
  import { borrowFocus, type Borrowed } from "$shared/lib/borrow-focus";
  import { chromeEntries } from "../lib/chrome-entries";
  import MenuHost from "./MenuHost.svelte";
  import FolderCreateEditor from "./FolderCreateEditor.svelte";

  let borrowed: Borrowed | null = null;
  const giveBack = (back: boolean) => {
    borrowed?.end(back);
    borrowed = null;
  };

  onMount(() => {
    void chromeMenu.init().catch(() => chromeMenu.dispose());
  });
  onDestroy(() => {
    giveBack(false);
    // One still open is merely put away; unanswered, it would open natively.
    const open = chromeMenu.current();
    if (open) chromeMenu.close(open.request);
    chromeMenu.dispose();
  });

  // The keyboard is lent as the menu is asked for and is back before its
  // choice runs, so a command that moves it has the last word. A menu native
  // ended gives it back here, as does one replaced by another.
  $effect.pre(() => {
    if (chromeMenu.current())
      untrack(() => {
        borrowed ??= borrowFocus((element) => element.closest(".ui-menu-point") !== null);
      });
    else untrack(() => giveBack(true));
  });
</script>

<MenuHost
  label={m.chrome_menu_label()}
  shown={chromeMenu.current()}
  entries={(menu) => chromeEntries(menu.items, favicons.forPage)}
  onselect={(menu, id) => {
    giveBack(true);
    chromeMenu.choose(menu.request, Number(id));
  }}
  onclose={(menu, refocus) => {
    // A menu that took this one's place has the keyboard now.
    if (chromeMenu.current()?.request === menu.request) giveBack(refocus);
    chromeMenu.close(menu.request);
  }}
  onfail={() => {
    giveBack(true);
    chromeMenu.dispose();
  }}
>
  {#snippet head(menu)}
    {#if menu.folder_editor}
      <FolderCreateEditor folder={menu.folder_editor} />
    {/if}
  {/snippet}
</MenuHost>
