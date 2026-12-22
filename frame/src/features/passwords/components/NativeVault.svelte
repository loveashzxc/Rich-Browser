<script lang="ts">
  import { onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import PasswordWorkspace, { type VaultSession } from "./PasswordWorkspace.svelte";

  let { profile }: { profile: string } = $props();
  let session = $state.raw<VaultSession | null>(null);
  let failed = $state(false);
  type Intent = Parameters<typeof commands.passwordSettings>[2];

  async function request(owner: string, scope: string | null, action: Intent) {
    try {
      const reply = await commands.passwordSettings(owner, scope, action);
      return reply.status === "ok" ? reply.data : null;
    } catch {
      return null;
    }
  }

  function connect(owner: string, scope: string): VaultSession {
    const send = (action: Intent) => request(owner, scope, action);
    const importLabel = m.onb_import_action() + " CSV";
    return {
      profile: owner,
      scope,
      back: m.ui_back(),
      loading: m.surface_loading(),
      labels: {
        title: m.menu_passwords(),
        summary: m.vault_local(),
        search: m.resource_search(),
        saved: m.resource_saved(),
        empty: m.vault_empty(),
        unavailable: m.vault_unavailable(),
        origin: m.permission_site(),
        username: m.page_request_sign_in_username(),
        note: m.work_note_text(),
        password: m.page_request_sign_in_password(),
        hidden: m.about_diagnostics_hide(),
        show: m.vault_show(),
        proving: m.surface_loading(),
        cancelled: m.vault_cancelled(),
        protect: "Windows Hello",
        importLabel,
        health: m.vault_health(),
        weak: m.vault_weak(),
        reused: m.vault_reused(),
      },
      actions: {
        labels: {
          edit: m.action_edit(),
          remove: m.note_delete(),
          confirm: m.vault_confirm(),
          generate: m.vault_generate(),
          replacement: m.vault_new(),
          save: m.search_save(),
          cancel: m.action_cancel(),
          failed: m.vault_cancelled(),
          unchanged: m.vault_keep(),
          generated: m.vault_generated(),
        },
        async generate() {
          const result = await send({ kind: "generate" });
          return result?.kind === "value" ? result.value : null;
        },
        async update(_, id, note, replacement) {
          return (await send({ kind: "edit", id, note, replacement }))?.kind === "done";
        },
        async remove(_, id) {
          return (await send({ kind: "delete", id }))?.kind === "done";
        },
      },
      importLabels: {
        title: importLabel,
        select: m.vault_choose(),
        cancel: m.action_cancel(),
        importCount: (n) => m.onb_import_action() + " · " + n,
        added: m.resource_new(),
        duplicates: m.vault_duplicates(),
        badRows: m.vault_invalid(),
        privateNote: m.vault_csv(),
        fileHint: m.vault_csv(),
        refused: m.vault_refused(),
        unavailable: m.vault_unavailable(),
        complete: (n) => m.resource_saved() + " · " + n,
        deleteManually: m.vault_csv(),
      },
      async list(_, health) {
        const result = await send({ kind: "list", health });
        return result?.kind === "rows"
          ? result.entries.map((row) => ({ ...row, note: row.note ?? undefined }))
          : null;
      },
      async reveal(_, id) {
        const result = await send({ kind: "reveal", id });
        return result?.kind === "value" ? result.value : null;
      },
      async select() {
        const result = await send({ kind: "pick" });
        if (result?.kind === "cancelled") return null;
        if (result?.kind !== "preview") throw new Error("CSV");
        return { ...result, fileName: result.name };
      },
      async commit(_, ticket) {
        const result = await send({ kind: "import", ticket });
        return result?.kind === "imported" ? result.count : null;
      },
      discard(_, ticket) {
        void send({ kind: "discard", ticket });
      },
    };
  }

  onMount(() => {
    const owner = profile;
    let active = true;
    const close = (token: string) => void request(owner, token, { kind: "close" });
    void request(owner, null, { kind: "open" }).then((reply) => {
      if (reply?.kind !== "open") {
        if (active) failed = true;
        return;
      }
      if (!active) {
        close(reply.scope);
        return;
      }
      session = connect(owner, reply.scope);
    });
    return () => {
      active = false;
      if (session) close(session.scope);
      session = null;
    };
  });
</script>

{#if session}
  <PasswordWorkspace {session} />
{:else}
  <p role="status">{failed ? m.vault_unavailable() : m.surface_loading()}</p>
{/if}
