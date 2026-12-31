<script lang="ts">
  import { tick, untrack } from "svelte";
  import { tabs } from "$domain/tabs";
  import { uiCommands as ui } from "$domain/ui-commands";
  import * as m from "$shared/i18n/messages";
  import { getLocale } from "$shared/i18n/runtime";
  import * as tabLayout from "$session/tab-layout.svelte";
  import {
    call,
    language,
    preference,
    place,
    type Anchor,
    type Catalog,
    type Info,
  } from "../lib/translation";

  type Phase = "offer" | "download" | "working" | "done" | "error";
  const locale = getLocale() as string;
  const target = language(locale);
  const names = new Intl.DisplayNames(locale, { type: "language" });
  const name = (code: string) => {
    const text = names.of(code) ?? code;
    return text.slice(0, 1).toLocaleUpperCase(locale) + text.slice(1);
  };
  const owner = {};
  let icon = $state<HTMLButtonElement>();
  let panel = $state<HTMLElement>();
  let anchor = $state<Anchor | null>(null);
  let popup = $state(false);
  let info = $state.raw<Info>();
  let catalog = $state.raw<Catalog>({ sources: [], targets: [] });
  // The language chosen for this page by hand, and the one its text is in.
  let manual = $state("");
  let found = $state("");
  let to = $state(target);
  const from = $derived(manual || (found === to ? "" : found));
  let phase = $state<Phase>("offer");
  let list = $state<"sources" | "targets" | null>(null);
  let answer = $state("");
  let copied = $state(false);
  let error = $state("");
  let total = $state(0);
  let received = $state(0);
  let busy = $state(false);
  let always = $state(false);
  let never = $state(false);
  let current = "";
  let revision = 0;
  let asks = 0;
  // Clicks in the page counted when the card opened; a later one closes it.
  let clicks: number | undefined;
  // A remounted toolbar must not replay the previous document's selection.
  let handled = untrack(() => ui.uiCommand().seq);
  const tab = $derived(tabs.activeId() ?? "");
  const url = $derived(tabs.activeTab()?.url ?? "");
  const profile = $derived(tabs.profile()?.kind === "incognito" ? undefined : tabs.profile()?.id);
  const fetching = $derived(tabs.activeTab()?.loading ?? false);
  const offered = $derived(!!from && !never && !anchor && !info?.job);
  const watching = $derived(!!info && (popup || !!info.job));
  const site = $derived(new URL(url || "about:blank").hostname);
  const loading = $derived(phase === "download" || phase === "working");
  const size = (n: number) => Math.ceil(n / 1000000).toLocaleString(locale);
  const codes = $derived(
    list
      ? catalog[list]
          .filter((code) => code !== (list === "sources" ? to : from))
          .sort((a, b) => name(a).localeCompare(name(b), locale))
      : [],
  );

  function args() {
    return { tab, doc: info?.doc, job: current, from, to, private: !profile };
  }
  function options() {
    always = preference(profile, "always." + from);
    never = preference(profile, "never." + site);
  }
  function detected(page: Info | undefined) {
    const source = language(page?.lang ?? "");
    return catalog.sources.includes(source) ? source : "";
  }
  function show() {
    clicks = undefined;
    popup = true;
  }
  function reset() {
    revision++;
    busy = false;
    list = null;
    copied = false;
    error = "";
    total = received = 0;
    answer = "";
    anchor = null;
    phase = info?.job ? "done" : "offer";
    current = info?.job ?? "";
    manual = "";
    found = info?.from || detected(info);
    to = info?.to || target;
    options();
  }
  function dismiss() {
    if (list) {
      list = null;
      return;
    }
    popup = false;
    if (anchor) {
      if (current && current !== info?.job) void call("release", args());
      reset();
    }
  }
  function failed(reason = m.translate_failed(), quiet = false) {
    error = reason;
    phase = "error";
    busy = false;
    if (!quiet && !popup) show();
  }
  async function restore() {
    if (anchor) {
      dismiss();
      return;
    }
    const active = args();
    revision++;
    busy = false;
    current = "";
    const previous = info;
    if (previous) info = { ...previous, job: "", from: "", to: "" };
    phase = "offer";
    total = received = 0;
    if (active.job) await call("restore", active);
  }
  async function processPage(op: "begin" | "next" | "resume", version: number, quiet = false) {
    const active = args();
    busy = true;
    let more = await call<boolean>(op, active);
    while (version === revision && more) more = await call<boolean>("next", active);
    if (version !== revision) return;
    busy = false;
    if (more === null) {
      if (op === "next" && (await call<Info>("info", { tab }))?.doc !== active.doc) return;
      if (version !== revision) return;
      await restore();
      if (version + 1 === revision) failed(undefined, quiet);
      return;
    }
    phase = "done";
    if (info) info = { ...info, job: current, from, to };
  }
  async function start(confirmed = false, automatic = false) {
    if (!from || !to || from === to || !info || busy) return;
    const version = ++revision;
    busy = true;
    current = crypto.randomUUID();
    const active = args();
    const needed = await call<number>("quote", active);
    if (version !== revision) return;
    if (needed === null) {
      failed(undefined, automatic);
      return;
    }
    total = needed;
    if (total && !confirmed) {
      phase = "offer";
      busy = false;
      if (!automatic && !popup) show();
      return;
    }
    if (total) {
      phase = "download";
      received = 0;
      const timer = setInterval(() => {
        void call<number>("progress", active).then((n) => {
          if (version === revision && n !== null) received = n;
        });
      }, 200);
      const ready = await call<boolean>("download", active);
      clearInterval(timer);
      if (version !== revision) return;
      if (!ready) {
        failed(m.translate_unavailable());
        return;
      }
      total = 0;
    }
    phase = "working";
    if (anchor) {
      const text = await call<string>("selection", active);
      if (version !== revision) return;
      busy = false;
      if (!text) {
        failed();
        return;
      }
      answer = text;
      phase = "done";
    } else {
      await processPage("begin", version, automatic);
    }
  }
  async function choose(code: string) {
    const source = list === "sources";
    list = null;
    if (!anchor && info?.job) await restore();
    if (source) manual = code;
    else to = code;
    total = 0;
    answer = "";
    copied = false;
    phase = "offer";
    options();
    if (!anchor) return;
    if (from) void start();
    else list = "sources";
  }
  async function selection() {
    if (busy || !info) return;
    const version = revision;
    const rect = await call<Anchor>("anchor", args());
    if (version !== revision || !rect) return;
    const own = await call<string>("language", args());
    if (version !== revision) return;
    reset();
    anchor = rect;
    found = own ?? "";
    options();
    show();
    phase = "offer";
    if (from) void start();
    else list = "sources";
  }
  function toggle() {
    if (popup) {
      list = null;
      dismiss();
      return;
    }
    show();
    if (!info) void refresh(tab).then(() => !info && popup && failed());
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(answer);
      copied = true;
    } catch {
      failed(m.work_code_copy_failed());
    }
  }
  function adopt(next: Info) {
    info = next;
    reset();
    if (next.job) void processPage("resume", revision);
    else if (from && !never && always && !popup) void start(false, true);
  }
  // The latest question wins; false means the page has not answered it.
  async function refresh(id: string) {
    const ask = ++asks;
    const version = revision;
    if (!catalog.sources.length) {
      const data = await call<Catalog>("catalog");
      if (data) catalog = data;
    }
    const next = await call<Info>("info", { tab: id });
    if (ask !== asks || id !== tab || version !== revision) return true;
    if (!next) return false;
    const previous = info;
    if (next.doc !== previous?.doc) {
      if (current) void call("release", args());
      if (previous) popup = false;
      adopt(next);
      return true;
    }
    if (popup) {
      if (clicks !== undefined && clicks !== next.action) {
        list = null;
        dismiss();
      }
      clicks = next.action;
    }
    if (busy || anchor || phase === "error") return true;
    if (!next.job && next.lang !== previous.lang && !manual) adopt(next);
    else {
      info = next;
      if (next.job && next.job === current && phase === "done") void processPage("next", revision);
    }
    return true;
  }
  // A page answers only once it is shown, so an unanswered question is
  // repeated for a second. The end of a load and a press each ask once more.
  async function check(id: string, live: () => boolean) {
    for (const wait of [100, 200, 300, 400, 0]) {
      if (!live() || (await refresh(id)) || !wait) return;
      await new Promise((resolve) => setTimeout(resolve, wait));
    }
  }
  $effect(() => {
    const id = tab;
    if (!id || !url) return;
    let live = true;
    untrack(() => {
      info = undefined;
      reset();
      popup = false;
      void check(id, () => live);
    });
    return () => {
      live = false;
      revision++;
      if (current) void call("release", { tab: id, job: current });
    };
  });
  let loaded = true;
  $effect(() => {
    const id = tab;
    const ended = !fetching && !loaded;
    loaded = !fetching;
    let live = true;
    if (ended && id) untrack(() => void check(id, () => live));
    return () => (live = false);
  });
  $effect(() => {
    const id = tab;
    if (!watching) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      if (!document.hidden) await refresh(id);
      if (live) timer = setTimeout(() => void poll(), 650);
    }
    untrack(() => void poll());
    return () => {
      live = false;
      clearTimeout(timer);
    };
  });
  $effect(() => {
    const command = ui.uiCommand();
    if (!command.seq || command.seq === handled || !info) return;
    handled = command.seq;
    if (command.id === "translate.selection:" + tab) untrack(() => void selection());
    if (command.id === "translate.page:" + tab)
      untrack(() => {
        list = null;
        dismiss();
        show();
      });
  });
  $effect(() => {
    const box = panel;
    const button = icon;
    if (!box || !button || !popup) return;
    function layout(element: HTMLElement, trigger: HTMLElement) {
      const p = place(
        anchor,
        trigger.getBoundingClientRect(),
        element.getBoundingClientRect(),
        document.querySelector(".stage-column")?.getBoundingClientRect(),
      );
      element.style.left = p.x + "px";
      element.style.top = p.y + "px";
      tabLayout.showRequestPanel(owner, element, () => {
        list = null;
        dismiss();
      });
    }
    const update = () => layout(box, button);
    const observer = new ResizeObserver(update);
    observer.observe(box);
    observer.observe(button);
    window.addEventListener("resize", update);
    void tick().then(() => {
      if (box.isConnected) update();
    });
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", update);
      tabLayout.hidePanel(owner);
    };
  });
  function outside(e: PointerEvent) {
    const path = e.composedPath();
    if (popup && panel && icon && !path.includes(panel) && !path.includes(icon)) {
      list = null;
      dismiss();
    }
  }
  const paths = {
    translate:
      "M2 4h7M5.500 2.500V4M8 4c-.6 2.600-2.600 4.700-5.500 6M3.700 6c.8 1.600 2.200 2.900 4 3.700M7.500 13.800l3-7 3 7M8.500 11.500h4",
    close: "m4.500 4.500 7 7m0-7-7 7",
    copy: "M6 6h7v7H6ZM3 10V3h7",
    down: "m5 6.500 3 3 3-3",
    arrow: "M3 8h10M9.500 4.500 13 8l-3.500 3.500",
    check: "m3.500 8.500 3 3 6-7",
  };
</script>

<svelte:window
  onpointerdown={outside}
  onkeydown={(e) => {
    if (popup && e.key === "Escape") {
      e.preventDefault();
      dismiss();
    }
  }}
/>
{#snippet glyph(kind: keyof typeof paths)}
  <svg
    width="16"
    height="16"
    viewBox="0 0 16 16"
    fill="none"
    stroke="currentColor"
    stroke-width="1.35"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"><path d={paths[kind]} /></svg
  >
{/snippet}
{#snippet automatic()}
  <span
    >{#if found}<small>{m.translate_auto()} ·</small>
      {names.of(found) ?? found}{:else}{m.translate_auto()}{/if}</span
  >
{/snippet}
<button
  type="button"
  class="trigger"
  class:done={!!info?.job}
  class:offered
  aria-expanded={popup}
  aria-label={m.page_menu_translate_page()}
  title={offered ? m.translate_ask() : undefined}
  bind:this={icon}
  onclick={toggle}>{@render glyph("translate")}</button
>
{#if popup}
  <div
    bind:this={panel}
    role="dialog"
    aria-label={anchor ? m.page_menu_translate() : m.page_menu_translate_page()}
    class="pop"
    class:menu={list !== null}
    class:selection={!!anchor && !list && phase !== "download" && !total}
  >
    {#if list}
      {#if list === "sources"}
        {#if !found}<p class="note" role="status">{m.translate_unsure()}</p>{/if}
        <button type="button" aria-pressed={!manual} onclick={() => void choose("")}
          >{@render automatic()}{#if !manual}{@render glyph("check")}{/if}</button
        >
        <hr />
      {/if}
      {#each codes as code (code)}
        {@const selected = code === (list === "sources" ? manual : to)}
        <button type="button" aria-pressed={selected} onclick={() => void choose(code)}
          >{name(code)}{#if selected}{@render glyph("check")}{/if}</button
        >
      {/each}
    {:else if anchor && phase !== "download" && !total}
      <header>
        <div class="way">
          <button type="button" disabled={busy} onclick={() => (list = "sources")}
            >{manual
              ? name(manual)
              : found
                ? m.translate_auto_found({ language: names.of(found) ?? found })
                : m.translate_auto()}</button
          >
          {@render glyph("arrow")}
          <button type="button" disabled={busy} onclick={() => (list = "targets")}
            >{name(to)} {@render glyph("down")}</button
          >
        </div>
        <button type="button" class="trigger" aria-label={m.panel_close()} onclick={dismiss}
          >{@render glyph("close")}</button
        >
      </header>
      {#if phase === "error"}
        <div class="txt" role="alert">{error}</div>
        <footer>
          <button type="button" onclick={() => void start()}>{m.panel_retry()}</button>
        </footer>
      {:else if !answer}
        <div class="txt" role="status" aria-label={m.translate_working()}>
          <div class="sk"></div>
          <div class="sk"></div>
          <div class="sk"></div>
        </div>
        <footer></footer>
      {:else}
        <div class="txt" dir="auto">{answer}</div>
        <footer>
          <button type="button" onclick={() => void copy()}
            >{@render glyph("copy")} {copied ? m.preview_copied() : m.translate_copy()}</button
          >
        </footer>
      {/if}
    {:else}
      <h2>
        {phase === "done"
          ? m.translate_done()
          : phase === "download"
            ? m.translate_loading()
            : phase === "working"
              ? m.translate_working()
              : m.translate_ask()}
      </h2>
      <div class="pair">
        <button type="button" class="lang" disabled={busy} onclick={() => (list = "sources")}
          >{#if manual}{name(manual)}{:else}{@render automatic()}{/if}{@render glyph(
            "down",
          )}</button
        >
        {@render glyph("arrow")}
        <button type="button" class="lang" disabled={busy} onclick={() => (list = "targets")}
          >{name(to)}{@render glyph("down")}</button
        >
      </div>
      {#if loading}
        {#if phase === "download"}
          <progress max={total} value={received} aria-label={m.translate_loading()}></progress>
          <p>{m.translate_progress({ done: size(received), total: size(total) })}</p>
        {/if}
        <button type="button" class="act quiet" onclick={() => void restore()}
          >{m.translate_cancel()}</button
        >
      {:else if phase === "error"}
        <p role="alert">{error}</p>
        <button type="button" class="act" onclick={() => void start(total > 0)}
          >{m.panel_retry()}</button
        >
      {:else}
        {#if phase === "done"}
          <button type="button" class="act quiet" onclick={() => void restore()}
            >{m.translate_original()}</button
          >
        {:else}
          <button
            type="button"
            class="act"
            disabled={!from || busy}
            onclick={() => void start(total > 0)}
            >{total ? m.translate_size({ size: size(total) }) : m.page_menu_translate()}</button
          >
        {/if}
        {#if profile && !anchor}
          <div>
            <label
              ><input
                type="checkbox"
                checked={always}
                disabled={!from}
                onchange={(e) =>
                  (always = preference(profile, "always." + from, e.currentTarget.checked))}
              />{m.translate_always()}</label
            >
            {#if phase !== "done"}<label
                ><input
                  type="checkbox"
                  checked={never}
                  onchange={(e) =>
                    (never = preference(profile, "never." + site, e.currentTarget.checked))}
                />{m.translate_never()}</label
              >{/if}
          </div>
        {/if}
        {#if phase !== "done"}
          <p>{manual || found ? m.translate_local() : m.translate_unsure()}</p>
        {/if}
      {/if}
    {/if}
  </div>
{/if}

<style>
  button {
    font: inherit;
    color: inherit;
    background: none;
    border: 0;
    cursor: pointer;
  }

  svg {
    display: block;
    flex: none;
  }

  .trigger {
    display: grid;
    place-items: center;
    flex: none;
    width: 32px;
    height: 32px;
    border-radius: var(--radius-panel-field);
  }

  .trigger.offered {
    position: relative;
  }

  .trigger.offered::after {
    content: "";
    position: absolute;
    top: 5px;
    right: 5px;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--translation-accent);
  }

  .trigger.done,
  .menu button[aria-pressed="true"] {
    color: var(--translation-accent);
  }

  .pop {
    position: fixed;
    z-index: 40;
    display: grid;
    gap: 14px;
    width: min(340px, 100vw - 20px);
    max-height: calc(100vh - 90px);
    padding: 16px;
    overflow: auto;
    border-radius: var(--radius-card);
    background: var(--translation-panel);
    color: var(--translation-text);
    box-shadow: var(--translation-shadow);
    font:
      13px/1.45 "Segoe UI Variable Text",
      "Segoe UI",
      sans-serif;
    text-align: left;
    overflow-wrap: anywhere;
    white-space: normal;
  }

  .pop:global([data-covered]) {
    visibility: hidden;
  }

  h2 {
    margin: 0;
    font-size: 15px;
    font-weight: 600;
  }

  p {
    margin: 0;
    color: var(--translation-muted);
  }

  .pair {
    display: grid;
    grid-template-columns: minmax(0, 166fr) 16px minmax(0, 110fr);
    gap: 8px;
    align-items: center;
    color: var(--translation-muted);
  }

  .lang {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    min-width: 0;
    min-height: 36px;
    padding: 5px 11px;
    border-radius: var(--radius-panel-field);
    background: var(--color-fill-hover);
    color: var(--translation-text);
    text-align: left;
  }

  small {
    color: var(--translation-muted);
    font-size: inherit;
  }

  hr {
    height: 1px;
    margin: 5px 8px;
    border: 0;
    background: var(--translation-hover);
  }

  .note {
    padding: 6px 11px 8px;
  }

  .act {
    min-height: 36px;
    padding: 0 15px;
    border-radius: var(--radius-translation-action);
    background: var(--translation-accent);
    color: var(--translation-on-accent);
    font-weight: 600;
  }

  .act:hover {
    filter: brightness(1.07);
  }

  .quiet {
    background: var(--translation-soft);
    color: var(--translation-text);
  }

  label {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 28px;
    cursor: pointer;
  }

  input {
    flex: none;
    accent-color: var(--translation-accent);
    width: 16px;
    height: 16px;
    margin: 0;
  }

  progress {
    width: 100%;
    height: 4px;
    overflow: hidden;
    border: 0;
    border-radius: 4px;
    accent-color: var(--translation-accent);
  }

  progress::-webkit-progress-bar {
    background: var(--translation-hover);
  }

  progress::-webkit-progress-value {
    background: var(--translation-accent);
  }

  .selection {
    display: block;
    width: min(392px, 100vw - 24px);
    padding: 0;
  }

  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 2px;
    padding: 8px 8px 0 10px;
  }

  .way {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 30px;
    padding: 0 8px;
    border-radius: var(--radius-panel-row);
    color: var(--translation-muted);
  }

  :where(.way) button {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 30px;
  }

  .txt {
    padding: 6px 18px 4px;
    font-size: 15.5px;
    line-height: 1.5;
    max-height: 190px;
    overflow: auto;
    user-select: text;
    white-space: pre-wrap;
  }

  footer {
    display: flex;
    align-items: center;
    gap: 4px;
    min-height: 48px;
    padding: 6px 10px 10px;
  }

  footer button {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    padding: 0 10px;
    border-radius: var(--radius-panel-field);
  }

  .sk {
    height: 11px;
    width: 96%;
    border-radius: var(--radius-translation-loading);
    background: var(--translation-hover);
    margin: 9px 0;
  }

  .sk:nth-child(2) {
    width: 88%;
  }

  .sk:last-child {
    width: 52%;
  }

  .menu {
    display: block;
    width: min(236px, 100vw - 24px);
    padding: 6px;
    border-radius: var(--radius-translation-menu);
    max-height: min(246px, 100vh - 90px);
  }

  .menu button {
    display: flex;
    width: 100%;
    min-height: 34px;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 0 11px;
    border-radius: var(--radius-panel-row);
    text-align: left;
  }

  button:disabled {
    opacity: 0.55;
    cursor: default;
  }

  button:focus-visible {
    outline: 2px solid var(--translation-accent);
    outline-offset: 2px;
  }

  .trigger:hover,
  .trigger[aria-expanded="true"],
  .way:hover,
  footer button:hover,
  .menu button:hover,
  button.lang:hover,
  .quiet:hover {
    background: var(--translation-hover);
  }

  @media (prefers-reduced-motion: no-preference) {
    .pop {
      animation: appear 0.16s cubic-bezier(0.16, 1, 0.3, 1);
    }

    .sk {
      animation: loading 1.1s ease-in-out infinite alternate;
    }
  }

  @keyframes appear {
    from {
      opacity: 0;
      translate: 0 -4px;
    }
  }

  @keyframes loading {
    to {
      opacity: 0.45;
    }
  }
</style>
