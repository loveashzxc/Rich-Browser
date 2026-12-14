<script lang="ts">
  import { tick } from "svelte";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";
  import { ArrowUpRight01Icon } from "../lib/icons";
  import { stageMade, type WorkStage } from "../lib/project-environment-thread";

  let {
    stages,
    active,
    askedAt,
    reveal,
  }: {
    stages: readonly WorkStage[];
    active: boolean;
    askedAt: ReadonlyMap<string, string>;
    reveal: (id: string) => void;
  } = $props();

  const batch = 24;
  let start = $state(0);
  let log = $state<HTMLElement>();
  let following = true;
  let first = true;
  const visible = $derived(stages.slice(start));

  // Preserve the reader's place when older exchanges are inserted.
  async function earlier() {
    const node = log;
    if (!node) return;
    following = false;
    const height = node.scrollHeight;
    const top = node.scrollTop;
    start = Math.max(0, start - batch);
    await tick();
    node.scrollTop = top + node.scrollHeight - height;
    if (!start) node.focus({ preventScroll: true });
  }

  $effect.pre(() => {
    const count = stages.length;
    if (first && count) {
      first = false;
      start = Math.max(0, count - batch);
    }
  });

  $effect(() => {
    const node = log;
    const last = stages.at(-1);
    if (!active || !node || !last || !following || !node.clientHeight) return;
    node.scrollTop = node.scrollHeight;
  });
</script>

<section
  class="conversation"
  aria-label={m.rich_work_dialog()}
  tabindex="-1"
  bind:this={log}
  onscroll={(event) => {
    const node = event.currentTarget;
    following = node.scrollHeight - node.clientHeight - node.scrollTop < 36;
  }}
>
  {#if start > 0}
    <button class="earlier" onclick={earlier}>{m.rich_work_earlier()}</button>
  {/if}
  {#each visible as stage (stage.card)}
    {@const reply = stage.reply?.view}
    {@const made = stageMade(stage)}
    <article>
      <header>
        <strong>{m.work_request_you()}</strong>
        <span>{askedAt.get(stage.card) ?? ""}</span>
        <button
          class="locate"
          onclick={() => reveal(stage.card)}
          aria-label={m.work_canvas_label()}
          title={m.work_canvas_label()}
        >
          <Icon icon={ArrowUpRight01Icon} size={16} />
        </button>
      </header>
      <p class="request" dir="auto">{stage.request}</p>
      {#each stage.turns.exchange as turn, index (index)}
        {#if turn.kind === "ask"}
          <p dir="auto">{turn.question}</p>
          {#if turn.answer}<p class="request" dir="auto">{turn.answer}</p>{/if}
        {:else}
          <p class="request" dir="auto">{turn.text}</p>
        {/if}
      {/each}
      {#if stage.trail.length}
        <details>
          <summary>{m.work_actions()} · {stage.trail.length}</summary>
          <ol>
            {#each stage.trail as step (step.key)}
              <li class:live={step.live} dir="auto">{step.text}</li>
            {/each}
          </ol>
        </details>
      {/if}
      {#if reply?.kind === "reply"}
        <strong class="speaker">{m.work_turn_agent()}</strong>
        {#if reply.headline}<h3 dir="auto">{reply.headline}</h3>{/if}
        {#if reply.text}<p dir="auto">{reply.text}</p>{/if}
        {#if reply.points.length}
          <ul>
            {#each reply.points as point, index (index)}<li dir="auto">{point}</li>{/each}
          </ul>
        {/if}
      {/if}
      {#each made as item (item.id)}
        <button class="result" onclick={() => reveal(item.id)} title={item.title}>
          <span dir="auto">{item.title}</span><Icon icon={ArrowUpRight01Icon} size={16} />
        </button>
      {/each}
    </article>
  {/each}
</section>

<style>
  .conversation {
    block-size: 100%;
    box-sizing: border-box;
    overflow: auto;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
    padding: 0 clamp(12px, 1.2vw, 22px);
    line-height: 1.6;
    overflow-wrap: anywhere;
    overflow-anchor: none;
  }

  article {
    padding-block: calc(10px + 0.45em);
    content-visibility: auto;
    contain-intrinsic-block-size: auto 220px;
  }

  article + article {
    border-block-start: 1px solid var(--color-border);
  }

  header,
  button {
    display: flex;
    align-items: center;
    gap: 0.45em;
  }

  header,
  summary,
  .speaker {
    font-size: var(--text-caption);
    color: var(--color-muted);
  }

  .speaker {
    display: block;
    margin-block-start: 12px;
  }

  h3 {
    font-size: 1.09em;
    font-weight: 600;
    margin: 4px 0;
  }

  p {
    margin: 6px 0;
    white-space: pre-wrap;
  }

  .request {
    background: var(--color-fill);
    border-radius: var(--radius-control);
    padding: 8px 12px;
  }

  ul,
  ol {
    padding-inline-start: 1.5em;
    margin: 6px 0;
  }

  summary,
  button {
    cursor: pointer;
    padding: 5px 6px;
    border-radius: var(--radius-control);
  }

  .result {
    inline-size: 100%;
    justify-content: space-between;
    text-align: start;
  }

  .live,
  .result:hover {
    color: var(--color-accent);
  }

  .locate {
    margin-inline-start: auto;
  }

  .result span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .earlier {
    margin: 8px auto 0;
  }

  summary:hover,
  button:hover {
    background: var(--color-fill-hover);
  }

  :focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  @media (height <= 820px) {
    article {
      padding-block: 10px;
    }
  }
</style>
