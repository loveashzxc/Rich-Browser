<script lang="ts">
  import { onMount } from "svelte";
  import Button from "$shared/ui/Button";
  import type { Answer } from "../lib/refusal";

  let {
    labels,
    generate,
    oncopy,
  }: {
    labels: { title: string; another: string; copy: string; failed: string };
    generate: () => Promise<string | null>;
    /** Native copies it, kept out of the clipboard history. */
    oncopy: (value: string) => Promise<Answer>;
  } = $props();

  let value = $state<string | null>(null);
  let said = $state<string | null>(null);
  let busy = $state(false);
  let alive = true;

  async function another() {
    if (busy) return;
    busy = true;
    said = null;
    const next = await generate().catch(() => null);
    if (!alive) return;
    busy = false;
    value = next;
    if (next === null) said = labels.failed;
  }

  async function copy() {
    if (busy || value === null) return;
    busy = true;
    const answer = await oncopy(value).catch((): Answer => ({ refused: labels.failed }));
    if (!alive) return;
    busy = false;
    said = "value" in answer ? answer.value : answer.refused;
  }

  onMount(() => {
    void another();
    return () => {
      alive = false;
      value = null;
    };
  });
</script>

<section class="generator" aria-label={labels.title}>
  <output aria-label={labels.title} dir="ltr">{value ?? ""}</output>
  <div class="buttons">
    <Button disabled={busy} onclick={another}>{labels.another}</Button>
    <Button variant="primary" disabled={busy || value === null} onclick={copy}>{labels.copy}</Button
    >
  </div>
  <p role="status">{said ?? ""}</p>
</section>

<style>
  .generator {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-row);
    background: var(--color-float);
    animation: enter var(--motion-page) var(--ease-emphasized) backwards;
  }

  output {
    min-block-size: 1.5em;
    font-family: var(--font-mono);
    font-size: var(--text-body);
    font-weight: 600;
    letter-spacing: 0.5px;
    overflow-wrap: anywhere;
    user-select: text;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }

  p {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  p:empty {
    display: none;
  }

  @keyframes enter {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
</style>
