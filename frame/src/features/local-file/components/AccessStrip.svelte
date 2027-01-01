<script lang="ts">
  import { untrack } from "svelte";
  import type { LocalFileAccess, Refusal } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";

  // A list that changes under the pointer must not be agreed to unread.
  const SETTLE_MS = 500;

  let { access, onallow }: { access: LocalFileAccess; onallow: () => void } = $props();
  const uid = $props.id();

  const reasons: Record<Refusal, () => string> = {
    missing: m.document_miss_missing,
    kind: m.document_miss_kind,
    outside: m.document_miss_outside,
    link: m.document_miss_link,
    cloud: m.document_miss_cloud,
    large: m.document_miss_large,
    limit: m.document_miss_limit,
    internet: m.document_miss_internet,
    unlisted: m.document_miss_unlisted,
    page: m.document_miss_page,
  };
  const asking = $derived(!access.granted && access.wanted.length > 0);
  const offered = $derived(asking && access.scope !== "never");
  const names = $derived(
    offered
      ? access.wanted.map((name) => ({ name, reason: "" }))
      : access.missed.map(({ name, reason }) => ({ name, reason: reasons[reason]() })),
  );
  // Where other people's files lie beside the page, the list is the agreement.
  let open = $state(untrack(() => offered && access.scope === "listed"));
  const agreement = $derived(access.scope === "listed" ? access.wanted.join("\n") : "");
  let since = 0;
  $effect.pre(() => {
    void agreement;
    since = performance.now();
  });
</script>

<div class="strip" role="region" aria-labelledby={`${uid}-title`}>
  <div class="row">
    <div class="said">
      <strong id={`${uid}-title`}
        >{asking ? m.document_need() : m.document_missed({ count: access.missed.length })}</strong
      >
      {#if asking}
        <span
          >{access.scope === "never"
            ? m.document_scope_never()
            : access.scope === "listed"
              ? m.document_scope_listed({ folder: access.folder })
              : m.document_scope_folder({ folder: access.folder })}</span
        >
      {/if}
    </div>
    {#if names.length > 0}
      <Button
        variant="ghost"
        size="compact"
        aria-expanded={open}
        aria-controls={`${uid}-list`}
        onclick={() => (open = !open)}>{m.document_files({ count: names.length })}</Button
      >
    {/if}
    {#if offered}
      <Button
        variant="primary"
        size="compact"
        onclick={() => {
          if (performance.now() - since >= SETTLE_MS) onallow();
        }}>{m.document_allow()}</Button
      >
    {/if}
  </div>
  {#if open && names.length > 0}
    <!-- A long list scrolls by keyboard. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <ul id={`${uid}-list`} tabindex="0" aria-label={m.document_files({ count: names.length })}>
      {#each names as { name, reason } (name)}
        <li>
          <bdi>{name}</bdi>{#if reason}<span>{reason}</span>{/if}
        </li>
      {/each}
      {#if access.more}<li><span>{m.document_more()}</span></li>{/if}
    </ul>
  {/if}
</div>

<style>
  .strip {
    padding: 8px 14px;
    border-block-end: 1px solid var(--color-border);
    background: var(--color-raised);
    color: var(--color-text);
    font-size: var(--text-label);
    line-height: 1.45;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 10px;
    align-items: center;
  }

  .said {
    flex: 1 1 260px;
    min-inline-size: 0;
    overflow-wrap: anywhere;
  }

  strong {
    font-weight: 550;
  }

  span {
    color: var(--color-muted);
  }

  ul {
    max-block-size: 168px;
    margin: 8px 0 0;
    padding: 6px 10px;
    overflow-y: auto;
    border-radius: var(--radius-inset);
    background: var(--color-fill);
    list-style: none;
  }

  ul:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: -2px;
  }

  li {
    display: flex;
    flex-wrap: wrap;
    gap: 0 12px;
    justify-content: space-between;
    padding-block: 3px;
    overflow-wrap: anywhere;
  }
</style>
