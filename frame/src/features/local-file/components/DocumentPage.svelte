<script lang="ts">
  import { onMount } from "svelte";
  import { commands } from "$shared/ipc/bindings";
  import { surface } from "$domain/surface";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";

  let { tab }: { tab: string } = $props();
  let pane: HTMLElement;
  let error = $state(false);
  let ready = $state(false);

  function area(): [number, number, number, number] {
    const box = pane.getBoundingClientRect();
    const px = (v: number) => Math.round(v * window.devicePixelRatio);
    return [px(box.left), px(box.top), px(box.width), px(box.height)];
  }
  onMount(() => {
    const id = tab;
    let live = true;
    let requested = false;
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
      void commands.localFile({ kind: "present", id, area: bounds }).then(
        (path) => {
          if (!live) return;
          if (!path) {
            error = true;
            return;
          }
          surface.setDocument(id, path);
          ready = true;
          sync();
        },
        () => {
          error = true;
        },
      );
    };
    const observer = new ResizeObserver(sync);
    observer.observe(pane);
    window.addEventListener("resize", sync);
    sync();
    return () => {
      live = false;
      observer.disconnect();
      window.removeEventListener("resize", sync);
      surface.setDocument(id, "");
      void commands.localFile({ kind: "hide", id }).catch(() => {});
    };
  });
</script>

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

<style>
  section {
    display: grid;
    place-items: center;
    width: 100%;
    height: 100%;
    color: var(--color-text);
  }

  div {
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
