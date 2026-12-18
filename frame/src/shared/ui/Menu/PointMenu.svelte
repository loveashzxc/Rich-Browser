<script lang="ts">
  /** A menu opened where the pointer is, with no trigger of its own: the
   *  right click on a page, and any other that names a point. */
  import { DropdownMenu } from "bits-ui";
  import { tick, untrack, type Snippet } from "svelte";
  import MenuRows from "./MenuRows.svelte";
  import MenuStep from "./MenuStep.svelte";
  import type { MenuEntry } from "./entries";
  import { keepInWindow, MENU_EDGE, placeAtPoint, type MenuPoint } from "./point";
  import "./popover.css";

  let {
    label,
    entries,
    at,
    material,
    head,
    onselect,
    onclose,
    onplace,
  }: {
    label: string;
    entries: MenuEntry[];
    at: MenuPoint;
    material?: "opaque";
    head?: Snippet;
    onselect: (id: string) => void;
    /** The menu is over without a choice. `refocus` is false when the person
     *  has already taken the keyboard somewhere else. */
    onclose: (refocus: boolean) => void;
    /** The panel stands at its final place, or has moved from it. */
    onplace?: (panel: HTMLElement) => void;
  } = $props();

  /** Focus still on its way here from the click that opened the menu. */
  const ARRIVING_MS = 200;

  let open = $state(true);
  let over = false;
  let frame = $state<HTMLElement>();
  let panel = $state<HTMLElement | null>(null);

  function finish(settle: () => void) {
    if (over) return;
    over = true;
    open = false;
    settle();
  }
  const close = (refocus: boolean) => finish(() => onclose(refocus));

  // Optional chrome editor, not normal point menus. Bits first puts focus on
  // its list root; wait for its mount, then select the native-projected name.
  $effect(() => {
    const root = panel;
    const input = root?.querySelector<HTMLInputElement>("[data-menu-initial-focus]");
    if (!input) return;
    const initial = requestAnimationFrame(() => {
      if (!input.isConnected || over) return;
      input.focus({ preventScroll: true });
      input.select();
    });
    return () => cancelAnimationFrame(initial);
  });

  function menuKey(event: KeyboardEvent) {
    if (event.key !== "Tab" || !panel?.querySelector("[data-menu-editor]")) {
      toggled(event);
      return;
    }
    const controls = Array.from(
      panel.querySelectorAll<HTMLElement>(
        "[data-menu-editor] input:not([disabled]), [data-menu-editor] button:not([disabled]), [role^=menuitem]:not([aria-disabled=true])",
      ),
    ).filter((control) => control.getClientRects().length > 0);
    if (!controls.length) return;
    event.preventDefault();
    event.stopPropagation();
    const current = controls.indexOf(document.activeElement as HTMLElement);
    const next =
      current < 0
        ? event.shiftKey
          ? controls.length - 1
          : 0
        : (current + (event.shiftKey ? -1 : 1) + controls.length) % controls.length;
    controls[next]?.focus();
  }

  // Measured and placed before the first paint: what carries the panel over
  // a page is cut to it, so the panel never travels or fades in.
  $effect(() => {
    const host = frame;
    const element = panel;
    if (!host || !element) return;
    const opened = untrack(() => at);
    let placed: MenuPoint | null = null;
    const place = () => {
      const box = element.getBoundingClientRect();
      const size = { width: Math.ceil(box.width), height: Math.ceil(box.height) };
      const room = { width: window.innerWidth, height: window.innerHeight };
      const next = placed ? keepInWindow(placed, size, room) : placeAtPoint(opened, size, room);
      placed ??= next;
      host.style.left = `${next.x}px`;
      host.style.top = `${next.y}px`;
      untrack(() => onplace?.(element));
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(element);
    return () => observer.disconnect();
  });

  $effect(() => {
    const since = performance.now();
    let held = document.hasFocus();
    let leaving: ReturnType<typeof setTimeout> | undefined;
    const arrived = () => {
      held = true;
      clearTimeout(leaving);
      // The keyboard came to the window, not yet to the menu in it.
      if (panel && !panel.contains(document.activeElement)) panel.focus({ preventScroll: true });
    };
    const left = () => {
      clearTimeout(leaving);
      leaving = setTimeout(
        () => {
          if (held && !document.hasFocus()) close(false);
        },
        Math.max(0, ARRIVING_MS - (performance.now() - since)),
      );
    };
    const scrolled = (event: Event) => {
      if (!(event.target instanceof Node && panel?.contains(event.target))) close(true);
    };
    const resized = () => close(true);
    window.addEventListener("focus", arrived);
    window.addEventListener("blur", left);
    window.addEventListener("wheel", scrolled, { capture: true, passive: true });
    window.addEventListener("resize", resized);
    return () => {
      clearTimeout(leaving);
      window.removeEventListener("focus", arrived);
      window.removeEventListener("blur", left);
      window.removeEventListener("wheel", scrolled, { capture: true });
      window.removeEventListener("resize", resized);
    };
  });

  // The keys that open a menu close it again. The menu key answers on its
  // release, so that the release does not open the page's menu once more.
  function toggled(event: KeyboardEvent) {
    const closes =
      event.type === "keyup" ? event.key === "ContextMenu" : event.shiftKey && event.key === "F10";
    if (!closes) return;
    event.preventDefault();
    event.stopPropagation();
    close(true);
  }
</script>

<div
  class="ui-menu-point"
  bind:this={frame}
  style:--bits-floating-available-height={`calc(100vh - ${2 * MENU_EDGE}px)`}
>
  <DropdownMenu.Root
    bind:open
    onOpenChange={(next) => {
      // A choice is told first, and says for itself that the menu is over.
      if (!next) void tick().then(() => close(true));
    }}
  >
    <DropdownMenu.ContentStatic
      bind:ref={panel}
      data-menu-material={material}
      class="ui-menu ui-menu-scroll"
      aria-label={label}
      onkeydown={menuKey}
      onkeyup={toggled}
      onCloseAutoFocus={(event) => event.preventDefault()}
    >
      <MenuStep dir="up" />
      {@render head?.()}
      <MenuRows
        {entries}
        nested="within"
        onselect={(id) =>
          finish(() => {
            onselect(id);
          })}
      />
      <MenuStep dir="down" />
    </DropdownMenu.ContentStatic>
  </DropdownMenu.Root>
</div>
