<script lang="ts">
  import { tick, untrack } from "svelte";
  import {
    Cancel01Icon,
    Clock01Icon,
    Copy01Icon,
    Delete02Icon,
    Download04Icon,
    FolderOpenIcon,
    MoreHorizontalIcon,
    PauseIcon,
    PlayIcon,
  } from "@hugeicons/core-free-icons";
  import * as notices from "$session/notice.svelte";
  import {
    DownloadSession,
    downloadProgress,
    filenameParts,
    finished,
    formatDownloadBytes,
  } from "$domain/downloads";
  import type { DownloadError, DownloadState, DownloadView } from "$shared/ipc/bindings";
  import { IS_MAC } from "$shared/platform";
  import Button from "$shared/ui/Button";
  import EmptyState from "$shared/ui/EmptyState";
  import Icon from "$shared/ui/Icon";
  import IconButton from "$shared/ui/IconButton";
  import * as m from "$shared/i18n/messages";
  import FileGlyph from "./FileGlyph.svelte";
  import { TransferRate, transferLine } from "../lib/transfer";
  import { downloadDetail, downloadErrors, downloadReason } from "../lib/errors";

  let { profile }: { profile: string } = $props();
  let session = $state.raw(untrack(() => new DownloadSession(profile)));
  $effect(() => {
    const next = new DownloadSession(profile);
    session = next;
    void next.start();
    return () => next.stop();
  });

  const labels: Record<DownloadState, () => string> = {
    pending: m.download_pending,
    receiving: m.download_receiving,
    paused: m.download_paused,
    held: m.download_held,
    cancelling: m.download_cancelling,
    finalizing: m.download_finalizing,
    completed: m.download_completed,
    deleted: m.download_deleted,
    cancelled: m.download_cancelled,
    interrupted: m.download_interrupted,
    failed: m.download_failed,
  };
  /** Only a folder problem has a fix here; anything else is the site's to retry. */
  const folderProblem = (error: DownloadError | null) =>
    error === "permission" ||
    error === "destination" ||
    error === "disk_full" ||
    error === "file_too_large";

  const rates = new TransferRate();
  const day = new Intl.DateTimeFormat(undefined, { dateStyle: "medium" });

  function dayOf(entry: DownloadView) {
    const at = new Date(Number(entry.created_at) * 1000);
    const today = new Date();
    const yesterday = new Date(today.getFullYear(), today.getMonth(), today.getDate() - 1);
    if (at.toDateString() === today.toDateString()) return m.history_today();
    if (at.toDateString() === yesterday.toDateString()) return m.history_yesterday();
    return day.format(at);
  }

  /** Newest first, under the day each began. */
  let days = $derived.by(() => {
    rates.retain(session.entries);
    const grouped: { label: string; entries: DownloadView[] }[] = [];
    const newest = session.entries.toSorted((a, b) => Number(b.created_at) - Number(a.created_at));
    for (const entry of newest) {
      const label = dayOf(entry);
      const last = grouped.at(-1);
      if (last?.label === label) last.entries.push(entry);
      else grouped.push({ label, entries: [entry] });
    }
    return grouped;
  });
  let clearable = $derived(session.entries.some(finished));

  // One row's actions at a time, like the approved panel: a quick action on
  // the row and a menu button opening the full list. Deleting the file asks
  // first, in the row itself, with the safe choice focused.
  let openMenuId = $state<string | null>(null);
  let confirmId = $state<string | null>(null);
  let cancelChoice = $state<HTMLButtonElement>();
  function toggleMenu(id: string) {
    confirmId = null;
    openMenuId = openMenuId === id ? null : id;
  }
  function closeMenu() {
    openMenuId = null;
    confirmId = null;
  }
  async function askDelete(entry: DownloadView) {
    openMenuId = entry.id;
    confirmId = entry.id;
    await tick();
    cancelChoice?.focus({ preventScroll: true });
  }
  async function erase(entry: DownloadView) {
    closeMenu();
    await session.perform({ kind: "delete_file", id: entry.id });
  }
  async function copyPath(entry: DownloadView) {
    const response = await session.perform({ kind: "copy_path", id: entry.id });
    closeMenu();
    if (response?.kind !== "path") return;
    try {
      await navigator.clipboard.writeText(response.path);
      notices.show(m.download_path_copied());
    } catch {
      // The native side verified the path; a refused clipboard leaves the
      // row's own error surface to say so.
    }
  }
  function hasMenu(entry: DownloadView) {
    return [
      "completed",
      "deleted",
      "pending",
      "receiving",
      "paused",
      "failed",
      "interrupted",
      "cancelled",
    ].includes(entry.state);
  }

  function hostOf(source: string) {
    try {
      return new URL(source).host || source;
    } catch {
      return source;
    }
  }

  function line(entry: DownloadView) {
    if (entry.state === "receiving") {
      const rate = rates.observe(entry.id, Number(entry.received));
      return transferLine(entry, rate) || labels.receiving();
    }
    if (entry.state === "pending")
      return entry.waiting === "site_permission"
        ? m.download_pending_site()
        : entry.waiting === "destination"
          ? m.download_pending_destination()
          : labels.pending();
    if (entry.state === "paused" && !entry.error) return m.download_user_paused();
    if (entry.state === "held")
      return entry.insecure ? m.download_held_insecure_prompt() : m.download_held_prompt();
    if (entry.state === "failed" || entry.state === "interrupted" || entry.state === "paused")
      return entry.error
        ? downloadReason(entry.error, entry.state === "paused")
        : labels[entry.state]();
    const where = entry.source_is_context
      ? m.download_source_context({ origin: entry.source })
      : hostOf(entry.source);
    if (entry.state === "completed")
      return `${formatDownloadBytes(entry.total ?? entry.received)} · ${where}`;
    return `${labels[entry.state]()} · ${where}`;
  }
</script>

{#snippet name(entry: DownloadView)}
  {@const parts = filenameParts(entry.filename)}
  <span class="name" title={entry.filename}
    ><span class="stem">{parts.stem}</span>{#if parts.extension}<span class="extension"
        >{parts.extension}</span
      >{/if}</span
  >
{/snippet}

<section
  class="downloads-list"
  aria-label={m.browser_downloads_title()}
  aria-busy={session.loading}
>
  {#if session.deletedUnsaved}
    <div class="notice" role="alert">{m.download_deleted_unsaved()}</div>
  {/if}
  {#if session.error}
    <div class="notice" role="alert">
      <p>{downloadErrors[session.error]()}</p>
      <Button size="compact" variant="ghost" onclick={() => void session.retry()}
        >{m.surface_retry()}</Button
      >
    </div>
  {/if}
  {#if session.cleanup.error}
    <div class="notice" role="alert">
      <p>{m.download_cleanup_error()}</p>
      <Button
        size="compact"
        variant="ghost"
        disabled={session.busy || session.cleanup.running}
        onclick={() => void session.perform({ kind: "retry_cleanup" })}
      >
        {session.cleanup.running ? m.download_cleanup_running() : m.download_cleanup_retry()}
      </Button>
    </div>
  {/if}
  {#if !session.supported}<p class="notice" role="status">{m.download_error_unsupported()}</p>{/if}
  {#if !session.entries.length && !session.error}
    {#if session.loading}<p class="loading" role="status">{m.download_loading()}</p>
    {:else}<EmptyState title={m.download_empty_title()} description={m.download_empty()}>
        {#snippet icon()}<Icon icon={Download04Icon} size={22} />{/snippet}
      </EmptyState>{/if}
  {/if}
  {#each days as group, index (group.label)}
    <div class="day">
      <h3>{group.label}</h3>
      {#if index === 0 && clearable}<Button
          size="compact"
          variant="ghost"
          aria-label={m.download_clear_label()}
          disabled={session.busy}
          onclick={() => void session.perform({ kind: "clear" })}>{m.download_clear()}</Button
        >{/if}
    </div>
    <ul>
      {#each group.entries as entry (entry.id)}
        {@const progress = downloadProgress(entry)}
        {@const problem =
          entry.state === "failed" ||
          entry.state === "interrupted" ||
          entry.state === "held" ||
          (entry.state === "paused" && entry.error !== null)}
        <li data-state={entry.state}>
          {#if entry.state === "completed"}<button
              type="button"
              class="body"
              aria-label={m.download_open_named({ name: entry.filename })}
              disabled={session.busy}
              onclick={() => void session.perform({ kind: "open", id: entry.id })}
            >
              <FileGlyph filename={entry.filename} />
              <span class="copy"
                >{@render name(entry)}<span class="line"
                  ><span class="complete">{m.download_completed()} · </span>{line(entry)}</span
                ></span
              >
            </button>{:else}<div class="body">
              <FileGlyph filename={entry.filename} alert={problem} />
              <span class="copy"
                >{@render name(entry)}<span
                  class="line"
                  title={entry.error
                    ? downloadDetail(entry.error, entry.state === "paused")
                    : undefined}>{line(entry)}</span
                >
                {#if entry.state === "receiving" || entry.state === "pending"}<span
                    class="track"
                    role="progressbar"
                    aria-label={m.download_progress({ name: entry.filename })}
                    aria-valuemin={0}
                    aria-valuemax={100}
                    aria-valuenow={progress === undefined ? undefined : Math.round(progress * 100)}
                    data-indeterminate={progress === undefined}
                    ><i style:transform={progress === undefined ? undefined : `scaleX(${progress})`}
                    ></i></span
                  >{/if}
                {#if problem && folderProblem(entry.error)}<span class="fixes">
                    {#if entry.error === "permission" && IS_MAC}<Button
                        size="compact"
                        variant="secondary"
                        onclick={() => session.openAccessSettings()}
                        >{m.download_allow_access()}</Button
                      >{/if}<Button
                      size="compact"
                      variant="ghost"
                      disabled={session.busy}
                      onclick={() => void session.perform({ kind: "choose_directory" })}
                      >{m.download_change_folder()}</Button
                    ></span
                  >{/if}</span
              >
            </div>{/if}
          <div class="row-actions">
            {#if entry.state === "held"}<span class="held-actions"
                ><Button
                  size="compact"
                  variant="secondary"
                  disabled={session.busy}
                  onclick={() => void session.perform({ kind: "keep", id: entry.id })}
                  >{m.download_keep()}</Button
                ><Button
                  size="compact"
                  variant="ghost"
                  disabled={session.busy}
                  onclick={() => void session.perform({ kind: "discard", id: entry.id })}
                  >{m.download_discard()}</Button
                ></span
              >{/if}
            <div class="quick">
              {#if entry.state === "receiving" && entry.can_toggle_transfer}<IconButton
                  icon={PauseIcon}
                  label={m.download_pause()}
                  size={16}
                  buttonSize={32}
                  disabled={session.busy}
                  onclick={() => void session.perform({ kind: "pause", id: entry.id })}
                />{:else if entry.state === "paused" && entry.can_toggle_transfer}<IconButton
                  icon={PlayIcon}
                  label={entry.error ? m.download_resume() : m.download_resume_paused()}
                  size={16}
                  buttonSize={32}
                  disabled={session.busy}
                  onclick={() => void session.perform({ kind: "resume", id: entry.id })}
                />{:else if entry.state === "completed"}<IconButton
                  icon={FolderOpenIcon}
                  label={m.download_reveal()}
                  size={16}
                  buttonSize={32}
                  disabled={session.busy}
                  onclick={() => void session.perform({ kind: "reveal", id: entry.id })}
                />{/if}
            </div>
            {#if hasMenu(entry)}<IconButton
                icon={MoreHorizontalIcon}
                label={m.download_actions()}
                size={16}
                buttonSize={32}
                haspopup="menu"
                expanded={openMenuId === entry.id}
                disabled={session.busy}
                onclick={() => toggleMenu(entry.id)}
              />{/if}
          </div>
          {#if openMenuId === entry.id && confirmId !== entry.id}<div
              class="options"
              role="menu"
              aria-label={m.download_actions()}
            >
              {#if entry.state === "completed"}<button
                  type="button"
                  role="menuitem"
                  class="option"
                  disabled={session.busy}
                  onclick={() => {
                    closeMenu();
                    void session.perform({ kind: "open", id: entry.id });
                  }}
                  ><Icon icon={FolderOpenIcon} size={16} /><span>{m.download_open()}</span></button
                ><button
                  type="button"
                  role="menuitem"
                  class="option"
                  disabled={session.busy}
                  onclick={() => {
                    closeMenu();
                    void session.perform({ kind: "reveal", id: entry.id });
                  }}
                  ><Icon icon={FolderOpenIcon} size={16} /><span>{m.download_reveal()}</span
                  ></button
                ><button
                  type="button"
                  role="menuitem"
                  class="option"
                  disabled={session.busy}
                  onclick={() => void copyPath(entry)}
                  ><Icon icon={Copy01Icon} size={16} /><span>{m.download_copy_path()}</span></button
                >{/if}
              {#if entry.state === "receiving" && entry.can_toggle_transfer}<button
                  type="button"
                  role="menuitem"
                  class="option"
                  disabled={session.busy}
                  onclick={() => {
                    closeMenu();
                    void session.perform({ kind: "pause", id: entry.id });
                  }}><Icon icon={PauseIcon} size={16} /><span>{m.download_pause()}</span></button
                >{/if}
              {#if entry.state === "paused" && entry.can_toggle_transfer}<button
                  type="button"
                  role="menuitem"
                  class="option"
                  disabled={session.busy}
                  onclick={() => {
                    closeMenu();
                    void session.perform({ kind: "resume", id: entry.id });
                  }}
                  ><Icon icon={PlayIcon} size={16} /><span
                    >{entry.error ? m.download_resume() : m.download_resume_paused()}</span
                  ></button
                >{/if}
              {#if entry.state === "pending" || entry.state === "receiving" || entry.state === "paused"}<button
                  type="button"
                  role="menuitem"
                  class="option"
                  disabled={session.busy}
                  onclick={() => {
                    closeMenu();
                    void session.perform({ kind: "cancel", id: entry.id });
                  }}
                  ><Icon icon={Cancel01Icon} size={16} /><span>{m.download_cancel()}</span></button
                >{/if}
              {#if finished(entry)}<button
                  type="button"
                  role="menuitem"
                  class="option"
                  disabled={session.busy}
                  onclick={() => {
                    closeMenu();
                    void session.perform({ kind: "forget", id: entry.id });
                  }}><Icon icon={Clock01Icon} size={16} /><span>{m.download_forget()}</span></button
                >{/if}
              {#if entry.state === "completed" && !IS_MAC}<button
                  type="button"
                  role="menuitem"
                  class="option danger"
                  disabled={session.busy}
                  onclick={() => void askDelete(entry)}
                  ><Icon icon={Delete02Icon} size={16} /><span>{m.download_delete_file()}</span
                  ></button
                >{/if}
            </div>{/if}
          {#if confirmId === entry.id}<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <div
              class="options confirm"
              role="group"
              aria-label={m.download_delete_file_confirm({ name: entry.filename })}
              data-confirm-for={entry.id}
              onkeydown={(event) => {
                if (event.key !== "Escape") return;
                event.stopPropagation();
                closeMenu();
              }}
            >
              <p class="confirm-text">
                <b>{m.download_delete_file_confirm({ name: entry.filename })}</b><br /><span
                  class="confirm-help">{m.download_delete_file_help()}</span
                >
              </p>
              <div class="confirm-actions">
                <Button size="compact" variant="ghost" bind:ref={cancelChoice} onclick={closeMenu}
                  >{m.action_cancel()}</Button
                ><Button
                  size="compact"
                  variant="danger"
                  disabled={session.busy}
                  onclick={() => void erase(entry)}>{m.download_delete_file()}</Button
                >
              </div>
            </div>{/if}
        </li>
      {/each}
    </ul>
  {/each}
  {#if session.next}<Button
      variant="ghost"
      disabled={session.loading || !session.canLoadMore}
      onclick={() => void session.reload(true)}>{m.download_more()}</Button
    >{/if}
</section>

<style>
  .downloads-list {
    display: grid;
    align-content: start;
    gap: 2px;
    min-width: 0;
  }

  .notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin: 4px 0 6px;
    padding: 8px 8px 8px 12px;
    border-radius: var(--radius-row);
    background: var(--color-fill);
    color: var(--color-text);
    font-size: var(--text-label);
  }

  .notice p,
  p.notice {
    margin: 0;
  }

  .loading {
    margin: 0;
    padding: 12px 8px;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .day {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 28px;
    margin: 8px 0 2px;
    padding-inline: 8px 2px;
  }

  .day:first-of-type {
    margin-block-start: 0;
  }

  h3 {
    margin: 0;
    color: var(--color-faint);
    font-size: 11px;
    font-weight: 550;
  }

  ul {
    display: grid;
    gap: 1px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  /* The approved .file row: 62px tall, 12px corners. The options open on
     their own wrapped line under the row, inside the same plate. */
  li {
    position: relative;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    min-height: 62px;
    gap: 4px;
    padding-inline-end: 6px;
    border-radius: var(--radius-file);
    transition: background-color var(--motion-instant) var(--ease-smooth);
  }

  li:hover,
  li:focus-within {
    background: var(--row-hover);
  }

  .body {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 11px;
    min-width: 0;
    padding: 8px;
    border: 0;
    border-radius: inherit;
    background: none;
    color: inherit;
    font: inherit;
    text-align: start;
  }

  /* With fixes under it the glyph stays beside the name, not mid-block. */
  .body:has(.fixes) {
    align-items: flex-start;
  }

  button.body {
    cursor: default;
  }

  button.body:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  button.body:active:not(:disabled) {
    scale: 0.99;
  }

  .copy {
    container-type: inline-size;
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 0;
  }

  /* Truncate the stem, never the extension: "Terax_0.8.6_aarc….dmg". */
  .name {
    display: flex;
    min-width: 0;
    color: var(--color-text);
    font-size: var(--text-label);
    font-weight: 500;
    white-space: nowrap;
  }

  .stem {
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .extension {
    flex: none;
  }

  .line {
    overflow: hidden;
    color: var(--color-muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  li:is(
      [data-state="cancelled"],
      [data-state="failed"],
      [data-state="interrupted"],
      [data-state="deleted"]
    )
    .name {
    color: var(--color-muted);
  }

  @container (width < 168px) {
    .complete {
      display: none;
    }
  }

  li:is([data-state="failed"], [data-state="interrupted"]) .line {
    color: var(--color-accent);
  }

  .track {
    position: relative;
    height: 5px;
    margin-block-start: 5px;
    overflow: hidden;
    border-radius: 2px;
    background: var(--color-fill);
  }

  .track i {
    display: block;
    height: 100%;
    border-radius: inherit;
    background: var(--color-accent);
    transform-origin: left center;
    transition: transform var(--motion-base) var(--ease-smooth);
  }

  .track:dir(rtl) i {
    transform-origin: right center;
  }

  .track[data-indeterminate="true"] i {
    width: 35%;
    animation: sweep 1.2s var(--ease-smooth) infinite;
  }

  .fixes {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-block-start: 6px;
    margin-inline-start: -2px;
  }

  .row-actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: 2px;
  }

  .held-actions {
    display: flex;
    flex: none;
    gap: 2px;
  }

  /* A held row carries its warning in full: the reason wraps instead of
     truncating, and Keep/Delete take their own line under the text,
     aligned with it like the choice under the question in DownloadStatus.
     Ordinary rows keep the single 62px line. */
  li[data-state="held"] .body {
    align-items: flex-start;
  }

  li[data-state="held"] .line {
    overflow: visible;
    white-space: normal;
    text-overflow: clip;
  }

  li[data-state="held"] .row-actions {
    flex-basis: 100%;
    justify-content: flex-start;
    padding-inline-start: 51px;
    padding-block-end: 6px;
  }

  /* The one quick action appears with the row, like the approved .quick;
     the menu button beside it always stands. */
  .quick {
    display: flex;
    flex: none;
    opacity: 0;
    transition: opacity var(--motion-instant) var(--ease-smooth);
  }

  li:hover .quick,
  li:focus-within .quick {
    opacity: 1;
  }

  /* The approved .options block: wide rows on the hover fill, 13px corners. */
  .options {
    flex-basis: 100%;
    display: grid;
    gap: 2px;
    margin: 2px 4px 8px 8px;
    padding: 9px;
    border-radius: calc(var(--radius-file) + 1px);
    background: var(--color-fill-hover);
  }

  .option {
    display: flex;
    align-items: center;
    gap: 11px;
    width: 100%;
    min-height: var(--u);
    padding: var(--g) 10px;
    border: 0;
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
    text-align: start;
    cursor: default;
    outline: none;
    transition:
      background-color var(--motion-instant) var(--ease-smooth),
      scale var(--motion-fast) var(--ease-smooth);
  }

  .option:disabled {
    opacity: 0.34;
  }

  .option:focus-visible {
    background: var(--row-active);
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  .option:hover:not(:disabled) {
    background: var(--row-active);
  }

  .option:active:not(:disabled) {
    scale: 0.95;
  }

  .option.danger {
    color: var(--color-danger);
  }

  .confirm-text {
    margin: 4px 6px 8px;
    font-size: var(--text-body);
    line-height: 1.45;
  }

  .confirm-help {
    color: var(--color-muted);
    font-size: 12px;
  }

  .confirm-actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    padding: 0 2px 2px;
  }

  @keyframes sweep {
    from {
      translate: -100% 0;
    }

    to {
      translate: 300% 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    li,
    .quick,
    .option,
    .track i {
      transition: none;
    }

    button.body:active:not(:disabled) {
      scale: none;
    }

    .track[data-indeterminate="true"] i {
      animation: none;
    }
  }
</style>
