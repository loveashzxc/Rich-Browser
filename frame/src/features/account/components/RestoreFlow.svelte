<!-- The first run on a new or reinstalled computer: bring the browser back. -->
<script lang="ts">
  import { onMount } from "svelte";
  import { account } from "$domain/account";
  import type { AccountCopy, AccountCounts, AccountKeep, AccountReply } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Checkbox from "$shared/ui/Checkbox";
  import { when } from "../lib/format";
  import { say } from "../lib/troubles";
  import CopyList from "./CopyList.svelte";
  import Restored from "./Restored.svelte";
  import Unlock from "./Unlock.svelte";

  let { ondone }: { ondone: () => void } = $props();

  let copies = $state.raw<AccountCopy[] | null>(null);
  let chosen = $state("");
  let summary = $state.raw<Extract<AccountReply, { kind: "summary" }> | null>(null);
  let wanted = $state<AccountKeep | null>(null);
  let restored = $state.raw<Extract<AccountReply, { kind: "restored" }> | null>(null);
  let pending = $state(false);
  let error = $state("");

  onMount(() => {
    void account.watch().then(() => {
      // Nothing to offer: a build without Google, or an account already here.
      const view = account.current();
      if (!view?.available || view.on) ondone();
    });
  });

  const view = $derived(account.current());
  const step = $derived(view?.step);

  const rows: [keyof AccountKeep, () => string, keyof AccountCounts | null][] = [
    ["passwords", m.account_keep_passwords, "passwords"],
    ["tabs", m.account_keep_tabs, "tabs"],
    ["bookmarks", m.account_keep_bookmarks, "bookmarks"],
    ["settings", m.account_keep_settings, null],
    ["notes", m.account_keep_notes, "notes"],
    ["extensions", m.account_keep_extensions, "extensions"],
    ["history", m.account_keep_history, null],
  ];
  const held = $derived(summary ? rows.filter(([key]) => summary!.holds[key]) : []);
  const all = $derived(held.every(([key]) => wanted?.[key]));
  const some = $derived(held.some(([key]) => wanted?.[key]));

  function google() {
    error = "";
    void account.signIn({ external: true, back: false });
  }
  function clean() {
    void account.call({ kind: "cancel" });
    ondone();
  }

  async function run(work: () => Promise<AccountReply | null>) {
    if (pending) return null;
    pending = true;
    error = "";
    const reply = await work();
    pending = false;
    const trouble = account.troubleOf(reply);
    if (trouble) error = say(trouble);
    return trouble ? null : reply;
  }

  async function list() {
    const reply = await run(() => account.call({ kind: "copies" }));
    if (reply?.kind !== "copies") return;
    copies = reply.copies;
    chosen = reply.copies[0]?.file ?? "";
  }
  async function read() {
    const reply = await run(() => account.call({ kind: "read", file: chosen }));
    if (reply?.kind !== "summary") return;
    summary = reply;
    wanted = { ...reply.holds };
  }
  async function restore() {
    const keep = wanted;
    if (!keep) return;
    const reply = await run(() => account.call({ kind: "restore", keep, save_first: false }));
    if (reply?.kind === "restored") restored = reply;
  }

  // Once the account opens, its copies are asked for.
  $effect(() => {
    if (view?.on && copies === null && !pending && !error) void list();
  });

  const picked = $derived(copies?.find((copy) => copy.file === chosen));
</script>

<div class="top" data-tauri-drag-region data-native-caption><b>Rich Browser</b></div>
<main class="restore">
  {#if restored}
    <h1>{restored.partial ? m.account_partly_title() : m.account_ready_title()}</h1>
    <Restored {restored} />
  {:else if view?.on && summary && wanted}
    <h1>{m.account_what_back()}</h1>
    {#if picked}<p>{picked.computer}, {when(picked.taken)}</p>{/if}
    <div class="card">
      {#each held as [key, label, count] (key)}
        <div class="row">
          <Checkbox
            label={label()}
            checked={wanted[key]}
            onchange={(value) => (wanted = { ...wanted!, [key]: value })}
          />
          {#if count}<span>{summary.counts[count]}</span>{/if}
        </div>
      {/each}
    </div>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    {#if pending}<p role="status">{m.account_going()}</p>{/if}
    <div class="buttons">
      <Button variant="primary" disabled={!some} {pending} onclick={restore}>
        {all ? m.account_restore_all() : m.account_restore_chosen()}
      </Button>
      <Button disabled={pending} onclick={() => (summary = null)}>{m.account_back()}</Button>
    </div>
  {:else if view?.on}
    <h1>{m.account_which_title()}</h1>
    <p>{m.account_which_text()}</p>
    {#if copies}<div class="card"><CopyList {copies} bind:chosen /></div>{/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="buttons">
      {#if chosen}<Button variant="primary" {pending} onclick={read}>{m.account_next()}</Button>
      {:else if error}<Button variant="primary" onclick={list}>{m.account_try_again()}</Button>{/if}
      <Button disabled={pending} onclick={ondone}>{m.account_start_clean()}</Button>
    </div>
  {:else if step?.kind === "password" && step.existing}
    <h1>{m.account_existing_title()}</h1>
    <Unlock>
      {#snippet left()}<Button onclick={clean}>{m.account_start_clean()}</Button>{/snippet}
    </Unlock>
  {:else}
    <h1>{m.account_first_title()}</h1>
    <p>{m.account_first_text()}</p>
    {#if step?.kind === "waiting"}<p role="status">{m.account_google_waiting()}</p>{/if}
    {#if step?.kind === "password"}<p role="status">{m.account_first_none()}</p>{/if}
    {#if step?.kind === "failed"}<p class="error" role="alert">{say(step.trouble)}</p>{/if}
    <div class="buttons">
      {#if step?.kind !== "password"}
        <Button variant="primary" onclick={google}>{m.account_sign_in()}</Button>
      {/if}
      <Button onclick={clean}>{m.account_start_clean()}</Button>
    </div>
    <p class="later">{m.account_later()}</p>
  {/if}
</main>

<style>
  .top {
    position: fixed;
    inset: 0 0 auto;
    display: flex;
    align-items: center;
    box-sizing: border-box;
    height: 44px;
    padding-inline: 16px;
    font-size: var(--text-label);
  }

  .restore {
    box-sizing: border-box;
    width: min(440px, calc(100vw - 48px));
    max-height: calc(100vh - 44px);
    margin: 44px auto 0;
    padding-block: max(32px, calc((100vh - 560px) / 2)) 32px;
    overflow-y: auto;
    color: var(--color-text);
  }

  h1 {
    margin: 0 0 8px;
    font-size: 24px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  p {
    margin: 0 0 16px;
    color: var(--color-muted);
    font-size: var(--text-body);
    line-height: 1.55;
  }

  .card {
    margin-block-end: 16px;
    padding: 4px 12px;
    border-radius: var(--radius-card);
    background: var(--color-surface);
    box-shadow: var(--shadow-card);
  }

  .row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding-block: 9px;
  }

  .row span {
    color: var(--color-muted);
    font-size: var(--text-label);
    font-variant-numeric: tabular-nums;
  }

  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-block-end: 16px;
  }

  .error {
    color: var(--color-danger);
  }

  .later {
    font-size: var(--text-label);
  }
</style>
