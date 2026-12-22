<script module lang="ts">
  import type { ComponentProps } from "svelte";
  import PasswordVault from "./PasswordVault.svelte";
  import PasswordImportPreview from "./PasswordImportPreview.svelte";

  type Vault = ComponentProps<typeof PasswordVault>;
  type ImportView = ComponentProps<typeof PasswordImportPreview>;
  type Items = Vault["entries"];
  type Preview = Extract<ImportView["state"], { kind: "preview" }>;
  // A privileged host supplies operations for a single generation. No file
  // path, password database, or native authority is derived from UI state.
  export type VaultSession = {
    profile: string;
    scope: string;
    labels: Vault["labels"];
    importLabels: ImportView["labels"];
    actions: NonNullable<Vault["actions"]>;
    reveal: Vault["reveal"];
    list: (scope: string, checkHealth: boolean) => Promise<Items | null>;
    select: (scope: string) => Promise<Preview | null>;
    discard: (scope: string, ticket: string) => void;
    commit: (scope: string, ticket: string) => Promise<number | null>;
    back: string;
    loading: string;
  };
</script>

<script lang="ts">
  import Button from "$shared/ui/Button";
  import { onMount } from "svelte";
  let { session }: { session: VaultSession } = $props();
  let entries = $state.raw<Items | null>(null);
  let preview = $state.raw<ImportView["state"] | null>(null);
  let busy = $state(false);
  let revision = 0;
  let alive = true;

  function discard() {
    if (preview?.kind === "preview") session.discard(session.scope, preview.ticket);
    preview = null;
  }

  onMount(() => {
    void refresh(false);
    return () => {
      alive = false;
      revision++;
      discard();
      entries = null;
    };
  });

  async function refresh(health: boolean) {
    if (!alive || busy) return;
    const token = ++revision;
    busy = true;
    try {
      const result = await session.list(session.scope, health);
      if (token === revision) entries = result;
    } catch {
      if (token === revision) entries = null;
    } finally {
      if (token === revision) busy = false;
    }
  }

  async function select() {
    if (!alive || busy) return;
    const token = ++revision;
    const owner = session;
    busy = true;
    try {
      const result = await owner.select(owner.scope);
      if (token !== revision) {
        if (result) owner.discard(owner.scope, result.ticket);
        return;
      }
      preview = result ?? { kind: "idle" };
    } catch {
      if (token === revision) preview = { kind: "refused" };
    } finally {
      if (token === revision) busy = false;
    }
  }

  async function commit(ticket: string) {
    if (!alive || busy || preview?.kind !== "preview" || preview.ticket !== ticket) return;
    const token = ++revision;
    const limit = preview.add;
    preview = null;
    busy = true;
    try {
      const count = await session.commit(session.scope, ticket);
      if (token === revision)
        preview =
          count !== null && Number.isSafeInteger(count) && count >= 0 && count <= limit
            ? { kind: "done", count }
            : { kind: "unavailable" };
    } catch {
      if (token === revision) preview = { kind: "unavailable" };
    } finally {
      if (token === revision) busy = false;
    }
  }

  function back() {
    if (busy) return;
    discard();
    void refresh(false);
  }

  async function settle(write: Promise<boolean>) {
    const accepted = await write;
    if (accepted && alive) await refresh(false);
    return accepted;
  }
</script>

{#if busy}
  <p role="status">{session.loading}</p>
{:else if preview}
  <PasswordImportPreview
    state={preview}
    labels={session.importLabels}
    onselect={select}
    oncancel={back}
    oncommit={commit}
  />
  {#if preview.kind !== "preview"}
    <Button onclick={back}>{session.back}</Button>
  {/if}
{:else}
  <PasswordVault
    scope={session.scope}
    entries={entries ?? []}
    status={entries ? "available" : "unavailable"}
    labels={session.labels}
    reveal={session.reveal}
    actions={{
      ...session.actions,
      update: (...args) => settle(session.actions.update(...args)),
      remove: (...args) => settle(session.actions.remove(...args)),
    }}
    onimport={() => {
      preview = { kind: "idle" };
    }}
    onhealth={() => refresh(true)}
  />
{/if}
