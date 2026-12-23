<script lang="ts">
  import { tick, untrack } from "svelte";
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
  /** Something was said below while the person read above. */
  let unseen = $state(false);
  /** What has been said, as far as a reader can tell it apart. */
  const said = $derived(
    stages
      .map((stage) => {
        const exchange = stage.turns.exchange;
        const answered = exchange.filter((turn) => turn.kind === "ask" && turn.answer).length;
        const view = stage.reply?.view;
        const words =
          view?.kind === "reply"
            ? view.headline.length + view.text.length + view.points.join("").length
            : 0;
        return `${stage.card}:${exchange.length}:${answered}:${words}:${stage.objects.length}`;
      })
      .join("|"),
  );
  let heard = "";
  $effect(() => {
    const now = said;
    untrack(() => {
      if (heard && now !== heard && !following) unseen = true;
      heard = now;
    });
  });

  const atEnd = (node: HTMLElement) => node.scrollHeight - node.clientHeight - node.scrollTop < 36;

  /** The first message being read, and where it stands under the top of the log. */
  let anchor: { card: string; offset: number } | null = null;
  /** The width the log is laid at; 0 while it is hidden. */
  let laid = 0;
  /** Placings begun and the last one finished; they differ while one runs. */
  let placing = 0;
  let placed = 0;

  function remember(node: HTMLElement) {
    // Scrolls a reflow or a placing causes are not the reader's.
    if (placing !== placed || !node.clientHeight || node.clientWidth !== laid) return;
    const top = node.getBoundingClientRect().top;
    const records = node.querySelectorAll<HTMLElement>("article");
    let low = 0;
    let high = records.length - 1;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (records[middle]!.getBoundingClientRect().bottom > top + 1) high = middle;
      else low = middle + 1;
    }
    const record = records[low];
    anchor = record
      ? { card: record.dataset.card!, offset: record.getBoundingClientRect().top - top }
      : null;
  }

  const recordOf = (node: HTMLElement, card: string) =>
    node.querySelector<HTMLElement>(`article[data-card="${CSS.escape(card)}"]`);

  // Messages out of sight are only estimated in height until they are drawn,
  // so a place is taken again once the ones around it have been.
  async function scrollLog(node: HTMLElement, to: () => number) {
    const turn = ++placing;
    for (let pass = 0; pass < 3 && turn === placing; pass++) {
      node.scrollTop = to();
      await new Promise(requestAnimationFrame);
    }
    if (turn !== placing) return;
    placed = turn;
    remember(node);
  }

  /** Where the log scrolls to for `record` to stand `offset` under its top. */
  const under = (node: HTMLElement, record: HTMLElement, offset: number) => () =>
    node.scrollTop +
    record.getBoundingClientRect().top -
    node.getBoundingClientRect().top -
    Math.max(offset, 1 - record.offsetHeight);

  // Collapsing, narrowing and widening hide or reflow the log: keep the place.
  $effect(() => {
    const node = log;
    if (!node) return;
    const observer = new ResizeObserver(() => {
      if (!node.clientHeight) {
        laid = 0;
        return;
      }
      laid = node.clientWidth;
      if (following) node.scrollTop = node.scrollHeight;
      else if (anchor) {
        const record = recordOf(node, anchor.card);
        if (record) void scrollLog(node, under(node, record, anchor.offset));
      }
    });
    observer.observe(node);
    return () => observer.disconnect();
  });

  /** Brings the record of a request into view; false when the conversation has none. */
  export async function show(card: string) {
    const index = stages.findIndex((stage) => stage.card === card);
    const node = log;
    if (index < 0 || !node) return false;
    following = false;
    if (index < start) start = Math.max(0, start - Math.ceil((start - index) / batch) * batch);
    await tick();
    const record = recordOf(node, card);
    if (!record) return false;
    await scrollLog(node, under(node, record, 0));
    record.focus({ preventScroll: true });
    following = atEnd(node);
    if (following) unseen = false;
    return true;
  }

  async function latest() {
    const node = log;
    if (!node) return;
    following = true;
    unseen = false;
    node.focus({ preventScroll: true });
    await scrollLog(node, () => node.scrollHeight);
  }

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
    following = atEnd(event.currentTarget);
    if (following) unseen = false;
    remember(event.currentTarget);
  }}
>
  {#if start > 0}
    <button class="earlier" onclick={earlier}>{m.rich_work_earlier()}</button>
  {/if}
  {#each visible as stage (stage.card)}
    {@const reply = stage.reply?.view}
    {@const made = stageMade(stage)}
    <article data-card={stage.card} tabindex="-1">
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
  {#if unseen}
    <button class="latest" onclick={latest}>{m.rich_work_latest()}</button>
  {/if}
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
    color: var(--color-accent-text);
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

  .latest {
    position: sticky;
    inset-block-end: 8px;
    margin: 0 auto;
    border: 1px solid var(--color-border);
    background: var(--color-surface);
  }

  summary:hover,
  button:hover {
    background: var(--color-fill-hover);
  }

  /* It floats over the messages, so it stays opaque under the pointer. */
  .latest:hover {
    background:
      linear-gradient(var(--color-fill-hover), var(--color-fill-hover)), var(--color-surface);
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
