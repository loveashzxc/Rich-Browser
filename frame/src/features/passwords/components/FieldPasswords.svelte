<script lang="ts">
  import { Key01Icon, ReloadIcon, SparklesIcon } from "@hugeicons/core-free-icons";
  import { onMount, tick, untrack } from "svelte";
  import { pagePasswords, type PressedField } from "$domain/page-passwords";
  import * as tabLayout from "$session/tab-layout.svelte";
  import * as m from "$shared/i18n/messages";
  import type { PagePasswordReply } from "$shared/ipc/bindings";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import { placeAt } from "../lib/place";
  import { refusal } from "../lib/refusal";
  import SiteIcon from "./SiteIcon.svelte";

  /** What the vault has for the field a person pressed. The page keeps the
   *  keyboard and is never told that this is here. */
  let {
    tab,
    field,
    onclose,
    onmanage,
  }: {
    tab: string;
    field: PressedField;
    onclose: () => void;
    onmanage: () => void;
  } = $props();

  type View =
    Extract<PagePasswordReply, { kind: "accounts" | "suggested" }> | { kind: "said"; text: string };

  /** A press meant for the page must not land on what just appeared there. */
  const SETTLE_MS = 500;
  const ROW = 54;
  const ROWS = 4;

  let view = $state.raw<View | null>(null);
  let root = $state<HTMLDivElement>();
  /** The account that was chosen, or 0 for the new password. */
  let chosen = $state<number | null>(null);
  let since = Number.POSITIVE_INFINITY;
  let inside = false;
  let alive = true;

  const tall = $derived(
    view?.kind === "accounts" ? Math.min(view.accounts.length, ROWS) * ROW + 58 : 190,
  );
  const place = $derived(placeAt(field.field, field.page, tall, window.innerHeight));

  function give(reply: PagePasswordReply | null) {
    if (reply?.kind === "accounts" || reply?.kind === "suggested")
      void pagePasswords.request(tab, { kind: "cancel", id: reply.id });
  }

  function show(reply: PagePasswordReply | null) {
    if (reply?.kind === "accounts" || reply?.kind === "suggested") {
      view = reply;
      if (!place) onclose();
    } else onclose();
  }

  async function open() {
    const reply = await pagePasswords.request(tab, { kind: field.fresh ? "suggest" : "find" });
    if (!alive) return give(reply);
    show(reply);
    await tick();
    since = performance.now();
  }

  /** Native keeps only the last password it made up. */
  async function another() {
    if (chosen !== null) return;
    const reply = await pagePasswords.request(tab, { kind: "suggest" });
    if (!alive) return give(reply);
    show(reply);
  }

  async function choose(account: number) {
    if (chosen !== null || !view || view.kind === "said") return;
    if (performance.now() - since < SETTLE_MS) return;
    const { id } = view;
    chosen = account;
    const reply = await pagePasswords.request(
      tab,
      view.kind === "accounts" ? { kind: "fill", id, account } : { kind: "use", id },
    );
    if (!alive) return;
    if (reply?.kind === "done") return leave();
    chosen = null;
    view = {
      kind: "said",
      text: refusal(reply?.kind === "refused" ? reply.reason : "unavailable"),
    };
  }

  /** Back to where the person was typing. */
  function leave() {
    if (inside) void pagePasswords.request(tab, { kind: "focus", page: true });
    onclose();
  }

  const stops = () =>
    Array.from(root?.querySelectorAll<HTMLElement>(".account:enabled, .acts button:enabled") ?? []);

  function pressed(event: KeyboardEvent) {
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      leave();
      return;
    }
    const all = stops();
    const at = all.indexOf(document.activeElement as HTMLElement);
    const next = new Map([
      ["ArrowDown", at + 1],
      ["ArrowUp", at - 1],
      ["Home", 0],
      ["End", all.length - 1],
    ]).get(event.key);
    if (next === undefined || all.length === 0) return;
    event.preventDefault();
    event.stopPropagation();
    all[(next + all.length) % all.length]?.focus();
  }

  // An arrow in the page's field is the person coming in. Only then does the
  // keyboard leave the page.
  $effect(() => {
    const { entered } = field;
    if (!entered) return;
    untrack(() => {
      const stop = stops().at(entered.last ? -1 : 0);
      if (!stop) return;
      stop.focus();
      void pagePasswords.request(tab, { kind: "focus", page: false });
    });
  });

  // Windows Hello takes the window's focus itself, which is nobody leaving.
  $effect(() => {
    if (field.left) untrack(() => chosen === null && onclose());
  });

  onMount(() => {
    void open();
    return () => {
      alive = false;
      if (view?.kind !== "said") give(view);
    };
  });

  const owner = {};
  $effect(() => {
    if (root) tabLayout.showRequestPanel(owner, root, onclose);
    return () => tabLayout.hidePanel(owner);
  });
</script>

<svelte:window
  onresize={onclose}
  onfocus={() => (inside = true)}
  onblur={() => {
    if (chosen !== null) return;
    if (inside) onclose();
    inside = false;
  }}
  onpointerdowncapture={(event) => {
    if (root && !root.contains(event.target as Node) && chosen === null) onclose();
  }}
/>

{#if view && place}
  <div
    bind:this={root}
    class="at"
    style:left={`${place.left}px`}
    style:width={`${place.width}px`}
    style:top={place.above ? null : `${place.edge}px`}
    style:bottom={place.above ? `${place.edge}px` : null}
  >
    <div
      class="window"
      data-surface
      class:above={place.above}
      role="dialog"
      tabindex="-1"
      aria-label={field.fresh ? m.page_password_strong() : m.page_password_fill()}
      style:max-height={`${place.room}px`}
      onkeydown={pressed}
    >
      {#if view.kind === "accounts"}
        {@const { origin, accounts } = view}
        <ul>
          {#each accounts as account, at (at)}
            <li>
              <button
                type="button"
                class="account"
                disabled={chosen !== null}
                aria-busy={chosen === at}
                onclick={() => void choose(at)}
              >
                <span class="mark" aria-hidden="true"
                  >{(account.username || account.note || "?").slice(0, 1).toUpperCase()}</span
                >
                <span class="text">
                  <b>{account.note || account.username}</b>
                  <small class:waiting={chosen === at}
                    >{chosen === at
                      ? m.page_password_hello()
                      : account.note
                        ? account.username
                        : "••••••••••••"}</small
                  >
                </span>
                <span class="site"><SiteIcon {origin} size={24} /></span>
              </button>
            </li>
          {/each}
        </ul>
      {:else if view.kind === "suggested"}
        <div class="new">
          <div class="head">
            <span class="mark" aria-hidden="true"><Icon icon={SparklesIcon} size={18} /></span>
            <span class="text">
              <b>{m.page_password_strong()}</b>
              <small>{m.page_password_strong_note()}</small>
            </span>
          </div>
          <code>{view.password}</code>
          <div class="acts">
            <button
              type="button"
              class="use"
              disabled={chosen !== null}
              onclick={() => void choose(0)}>{m.page_password_use()}</button
            >
            <IconButton
              icon={ReloadIcon}
              label={m.vault_generator_another()}
              size={16}
              disabled={chosen !== null}
              onclick={() => void another()}
            />
          </div>
        </div>
      {:else}
        <p role="alert">{view.text}</p>
      {/if}
      <footer>
        <Icon icon={Key01Icon} size={14} />
        <span>{m.page_password_rich()}</span>
        <button type="button" onclick={onmanage}>{m.page_password_manage_short()}</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .at {
    position: fixed;
    z-index: 40;
  }

  .window {
    display: flex;
    flex-direction: column;
    padding: 6px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-menu);
    outline: none;
    background: var(--color-menu);
    box-shadow: var(--shadow-raised);
    transform-origin: 24px top;
    animation: unfold var(--motion-page) var(--ease-emphasized) backwards;
    color: var(--color-text);
    font-size: var(--text-body);
    line-height: 1.35;
  }

  .window.above {
    transform-origin: 24px bottom;
  }

  ul {
    display: grid;
    flex: 0 1 auto;
    grid-template-columns: minmax(0, 1fr);
    min-block-size: 0;
    max-block-size: 243px;
    margin: 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
  }

  button {
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    transition: background-color var(--motion-fast) var(--ease-out);
  }

  .account,
  .head {
    display: flex;
    align-items: center;
    gap: 11px;
    text-align: start;
  }

  .account {
    inline-size: 100%;
    min-block-size: 54px;
    padding: 7px 10px;
    border-radius: var(--radius-row);
  }

  .mark {
    display: grid;
    place-items: center;
    flex: none;
    inline-size: 36px;
    block-size: 36px;
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--color-accent) 18%, transparent);
    color: var(--color-accent-text);
    font-weight: 700;
  }

  .text {
    display: grid;
    flex: 1;
    min-inline-size: 0;
  }

  .text > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .text b {
    font-weight: 620;
  }

  small {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .site {
    transition: scale var(--motion-base) var(--ease-emphasized);
  }

  .account:where(:enabled):is(:hover, :focus-visible) .site {
    scale: 1.12;
  }

  .new {
    display: grid;
    gap: 10px;
    padding: 10px 10px 8px;
  }

  code {
    font: 600 15px/1.4 var(--font-mono);
    overflow-wrap: anywhere;
    user-select: text;
  }

  .acts {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 6px;
  }

  .use {
    min-block-size: 36px;
    border-radius: var(--radius-control);
    background: var(--color-accent);
    color: var(--color-on-accent);
    font-weight: 620;
  }

  .use:disabled {
    opacity: 0.6;
  }

  .acts > :global(:last-child) {
    background: var(--color-fill);
  }

  p {
    margin: 0;
    padding: 12px 10px;
    overflow-wrap: anywhere;
  }

  footer {
    display: flex;
    align-items: center;
    flex: none;
    gap: 8px;
    margin: 5px 4px 0;
    padding: 7px 2px 2px 6px;
    border-block-start: 1px solid var(--color-menu-separator);
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  footer span {
    flex: 1;
  }

  footer button {
    min-block-size: 28px;
    padding: 0 9px;
    border-radius: var(--radius-control);
    color: var(--color-text);
  }

  button:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: -2px;
  }

  .account:where(:enabled):hover,
  footer button:hover {
    background: var(--color-fill);
  }

  @keyframes unfold {
    from {
      opacity: 0;
      transform: translateY(-6px) scale(0.97);
    }
  }

  @media (prefers-reduced-motion: no-preference) {
    .waiting {
      animation: wait 1.1s ease-in-out infinite alternate;
    }
  }

  @keyframes wait {
    to {
      opacity: 0.45;
    }
  }
</style>
