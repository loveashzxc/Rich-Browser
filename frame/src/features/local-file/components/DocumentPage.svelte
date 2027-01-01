<script lang="ts">
  import { onMount } from "svelte";
  import { commands, type LocalFileAccess } from "$shared/ipc/bindings";
  import { events } from "$shared/ipc/native-events";
  import { holdChromeModal, surface } from "$domain/surface";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import ChromeDialog from "$shared/ui/ChromeDialog";
  import AccessStrip from "./AccessStrip.svelte";
  import LinkQuestion from "./LinkQuestion.svelte";

  let { tab }: { tab: string } = $props();
  let pane: HTMLElement;
  let error = $state(false);
  let ready = $state(false);
  let access = $state.raw<LocalFileAccess | null>(null);
  let allow = $state(() => {});
  let answer = $state<(open: boolean) => void>(() => {});
  // The internet alone is no news for a local page that asked for nothing beside it.
  const strip = $derived(
    !!access &&
      (access.wanted.length > 0 && !access.granted
        ? true
        : access.missed.some(({ reason }) => access?.granted || reason !== "internet")),
  );

  function area(): [number, number, number, number] {
    const box = pane.getBoundingClientRect();
    const px = (v: number) => Math.round(v * window.devicePixelRatio);
    return [px(box.left), px(box.top), px(box.width), px(box.height)];
  }
  onMount(() => {
    const id = tab;
    let live = true;
    let requested = false;
    // One presentation at a time counts: a later one outdates the earlier.
    let turn = 0;
    const settle = (next: Promise<LocalFileAccess | null>) => {
      const own = turn;
      void next.then(
        (view) => {
          if (live && own === turn) access = view;
        },
        () => {},
      );
    };
    const sync = () => {
      if (!live || !id || error) return;
      const bounds = area();
      if (bounds[2] <= 0 || bounds[3] <= 0) return;
      if (ready) {
        void commands.localFile({ kind: "resize", id, area: bounds }).catch(() => {
          error = true;
        });
        return;
      }
      if (requested) return;
      requested = true;
      const own = turn;
      void commands.localFile({ kind: "present", id, area: bounds }).then(
        (path) => {
          if (!live || own !== turn) return;
          if (!path) {
            error = true;
            access = null;
            return;
          }
          surface.setDocument(id, path);
          ready = true;
          sync();
          settle(commands.localFileAccess({ kind: "show", id }));
        },
        () => {
          if (own === turn) error = true;
        },
      );
    };
    const reopen = () => {
      turn += 1;
      requested = false;
      ready = false;
      error = false;
      sync();
    };
    allow = () => {
      const own = turn;
      void commands.localFileAccess({ kind: "allow", id }).then(
        (view) => {
          if (!live || !view || own !== turn) return;
          access = null;
          reopen();
        },
        () => {},
      );
    };
    answer = (open) => settle(commands.localFileAccess({ kind: "link", id, open }));
    const changed = events.localFileChanged.listen(({ payload }) => {
      if (payload.id !== id) return;
      if (payload.reopen) reopen();
      else settle(commands.localFileAccess({ kind: "show", id }));
    });
    const observer = new ResizeObserver(sync);
    observer.observe(pane);
    window.addEventListener("resize", sync);
    sync();
    return () => {
      live = false;
      void changed.then((stop) => stop());
      observer.disconnect();
      window.removeEventListener("resize", sync);
      surface.setDocument(id, "");
      void commands.localFile({ kind: "hide", id }).catch(() => {});
    };
  });
</script>

<div class="document">
  {#if access && strip}<AccessStrip {access} onallow={allow} />{/if}
  <section bind:this={pane} aria-label={m.document_open()}>
    {#if error}
      <div role="alert">
        <h2>{m.document_error()}</h2>
        <p>{m.document_help()}</p>
        <Button onclick={() => void commands.localFile({ kind: "pick" }).catch(() => {})}
          >{m.document_open()}</Button
        >
      </div>
    {:else if !ready}
      <p role="status">{m.surface_loading()}</p>
    {/if}
  </section>
</div>

<ChromeDialog
  bind:open={
    () => !!access?.link,
    (open) => {
      if (!open && access?.link) answer(false);
    }
  }
  title={m.document_link_title()}
  description={m.document_link_note()}
  hold={holdChromeModal}
>
  {#if access?.link}<LinkQuestion link={access.link} onanswer={answer} />{/if}
</ChromeDialog>

<style>
  .document {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    width: 100%;
    height: 100%;
  }

  section {
    display: grid;
    grid-row: 2;
    place-items: center;
    min-height: 0;
    color: var(--color-text);
  }

  section > div {
    display: grid;
    justify-items: center;
    gap: 14px;
    max-width: 32em;
    padding: 24px;
    text-align: center;
  }

  p {
    color: var(--color-muted);
  }
</style>
