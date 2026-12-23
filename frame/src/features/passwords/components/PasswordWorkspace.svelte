<script module lang="ts">
  import type { ComponentProps } from "svelte";
  import type { Answer } from "../lib/refusal";
  import PasswordVault from "./PasswordVault.svelte";
  import PasswordImportPreview from "./PasswordImportPreview.svelte";
  import PasswordGenerator from "./PasswordGenerator.svelte";
  import PasswordNewEntry, { type NewLogin } from "./PasswordNewEntry.svelte";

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
    copy: Vault["oncopy"];
    copyName: Vault["oncopyname"];
    /** Says why a login was not saved, or `null` once it was. */
    add: (login: NewLogin) => Promise<string | null>;
    generate: () => Promise<string | null>;
    copyNew: ComponentProps<typeof PasswordGenerator>["oncopy"];
    addLabels: ComponentProps<typeof PasswordNewEntry>["labels"];
    generatorLabels: ComponentProps<typeof PasswordGenerator>["labels"];
    list: (scope: string, checkHealth: boolean) => Promise<Items | null>;
    select: (scope: string) => Promise<Preview | null>;
    discard: (scope: string, ticket: string) => void;
    commit: (scope: string, ticket: string) => Promise<number | null>;
    exportLabels: {
      title: string;
      body: string;
      confirm: string;
      cancel: string;
    };
    /** Native asks for the place and for Windows Hello. `null` when the
     *  person chose no place, otherwise what came of it, in words. */
    save: (scope: string) => Promise<Answer | null>;
    back: string;
    loading: string;
  };
</script>

<script lang="ts">
  import { holdChromeModal } from "$domain/surface";
  import Button from "$shared/ui/Button";
  import ChromeDialog from "$shared/ui/ChromeDialog";
  import { onMount } from "svelte";
  let { session }: { session: VaultSession } = $props();
  let entries = $state.raw<Items | null>(null);
  let preview = $state.raw<ImportView["state"] | null>(null);
  /** What stands above the list, if anything. */
  let tool = $state<"add" | "generate" | null>(null);
  let busy = $state(false);
  let warned = $state(false);
  let exporting = $state(false);
  let exported = $state.raw<Answer | null>(null);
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

  async function save() {
    warned = false;
    if (!alive || exporting) return;
    exporting = true;
    exported = null;
    const answer = await session.save(session.scope);
    if (!alive) return;
    exporting = false;
    exported = answer;
  }

  function back() {
    if (busy) return;
    discard();
    void refresh(false);
  }

  async function settle(write: Promise<string | null>) {
    const refused = await write;
    if (refused === null && alive) await refresh(false);
    return refused;
  }

  async function add(login: NewLogin) {
    const refused = await session.add(login);
    if (refused === null && alive) {
      tool = null;
      await refresh(false);
    }
    return refused;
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
  {#if tool === "add"}
    <div class="tool">
      <PasswordNewEntry
        labels={session.addLabels}
        generate={session.generate}
        onsave={add}
        oncancel={() => (tool = null)}
      />
    </div>
  {:else if tool === "generate"}
    <div class="tool">
      <PasswordGenerator
        labels={session.generatorLabels}
        generate={session.generate}
        oncopy={session.copyNew}
      />
    </div>
  {/if}
  {#if exported}
    <p class="tool said" role={"refused" in exported ? "alert" : "status"}>
      {"refused" in exported ? exported.refused : exported.value}
    </p>
  {/if}
  <PasswordVault
    scope={session.scope}
    entries={entries ?? []}
    status={entries ? "available" : "unavailable"}
    labels={session.labels}
    reveal={session.reveal}
    oncopy={session.copy}
    oncopyname={session.copyName}
    onadd={() => (tool = tool === "add" ? null : "add")}
    ongenerate={() => (tool = tool === "generate" ? null : "generate")}
    actions={{
      ...session.actions,
      update: (...args) => settle(session.actions.update(...args)),
      remove: (...args) => settle(session.actions.remove(...args)),
    }}
    onimport={() => {
      preview = { kind: "idle" };
    }}
    onexport={exporting
      ? undefined
      : () => {
          exported = null;
          warned = true;
        }}
    onhealth={() => refresh(true)}
  />
{/if}
<ChromeDialog
  bind:open={warned}
  hold={holdChromeModal}
  title={session.exportLabels.title}
  description={session.exportLabels.body}
>
  <!-- Cancel comes first, so the dialog opens with the focus on it. -->
  <footer>
    <Button onclick={() => (warned = false)}>{session.exportLabels.cancel}</Button>
    <Button variant="primary" onclick={() => void save()}>{session.exportLabels.confirm}</Button>
  </footer>
</ChromeDialog>

<style>
  .tool {
    inline-size: min(100%, 754px);
    margin-inline: auto;
    padding-inline: 14px;
  }

  .said {
    margin-block: 0;
    padding-block-start: 14px;
    font-size: var(--text-body);
    line-height: 1.5;
  }
</style>
