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
    const sync = () => {
      if (live && ready)
        void commands.localFile({ kind: "resize", id, area: area() }).catch(() => {
          error = true;
        });
    };
    const observer = new ResizeObserver(sync);
    observer.observe(pane);
    window.addEventListener("resize", sync);
    const frame = requestAnimationFrame(() => {
      void commands.localFile({ kind: "present", id, area: area() }).then(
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
    });
    return () => {
      live = false;
      cancelAnimationFrame(frame);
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
