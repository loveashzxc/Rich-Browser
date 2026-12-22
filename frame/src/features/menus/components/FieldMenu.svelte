<script lang="ts">
  /** The menu of chrome's own text fields and of words that can be copied.
   *  Nothing of it is native's: the field stays as it was beneath it. */
  import { flushSync, onDestroy, onMount, untrack } from "svelte";
  import { chromeMenu } from "$domain/chrome-menu";
  import { pageMenu } from "$domain/page-menu";
  import * as m from "$shared/i18n/messages";
  import { borrowFocus, type Borrowed } from "$shared/lib/borrow-focus";
  import type { MenuEntry } from "$shared/ui/Menu";
  import { act, fieldAt, fieldEntries, wordEntries, wordsAt, type Field } from "../lib/fields";
  import MenuHost from "./MenuHost.svelte";

  let { onsearchsettings }: { onsearchsettings: () => void } = $props();

  type Open = {
    request: number;
    x: number;
    y: number;
    field: Field | null;
    entries: MenuEntry[];
    borrowed: Borrowed;
  };
  let shown = $state.raw<Open | null>(null);
  let last = 0;

  function open(event: MouseEvent) {
    const target = event.target;
    if (event.defaultPrevented || !(target instanceof Element)) return;
    if (import.meta.env.DEV && event.altKey) return;
    const field = fieldAt(target);
    if (!field && !wordsAt(target)) return;
    // A field inside a row with a menu of its own is the nearer of the two.
    event.preventDefault();
    event.stopPropagation();
    if (shown) {
      // Detach the previous focus layer before restoring the field. Otherwise
      // its deferred focus-out callback runs after that layer was destroyed.
      const prior = shown;
      flushSync(() => (shown = null));
      prior.borrowed.end(true);
    }
    for (const other of [pageMenu, chromeMenu]) {
      const menu = other.current();
      if (menu) other.close(menu.request, true);
    }
    if (field && document.activeElement !== field) field.focus({ preventScroll: true });
    shown = {
      request: (last += 1),
      x: event.clientX,
      y: event.clientY,
      field,
      entries: field ? fieldEntries(field) : wordEntries(),
      borrowed: borrowFocus((element) => element.closest(".ui-menu-point") !== null),
    };
  }

  /** True if what the menu was opened for has the keyboard again. */
  function close(menu: Open | null, back: boolean): boolean {
    if (!menu || shown !== menu) return false;
    shown = null;
    return menu.borrowed.end(back);
  }

  function choose(menu: Open, id: string) {
    if (!close(menu, true)) return;
    if (id === "settings") onsearchsettings();
    else act(id, menu.field);
  }

  onMount(() => {
    window.addEventListener("contextmenu", open, true);
    return () => window.removeEventListener("contextmenu", open, true);
  });
  onDestroy(() => close(shown, false));

  // One menu at a time, and none once native says the page was scrolled.
  $effect(() => {
    if (chromeMenu.current() || pageMenu.current()) untrack(() => close(shown, true));
  });
  const before = chromeMenu.sweeps();
  $effect(() => {
    if (chromeMenu.sweeps() !== before) untrack(() => close(shown, true));
  });
</script>

<MenuHost
  label={m.chrome_menu_label()}
  {shown}
  entries={(menu) => menu.entries}
  onselect={choose}
  onclose={close}
  onfail={() => close(shown, true)}
/>
