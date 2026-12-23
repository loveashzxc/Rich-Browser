<script lang="ts">
  import { onMount } from "svelte";
  import { profiles } from "$domain/profiles";
  import * as m from "$shared/i18n/messages";
  import { commands } from "$shared/ipc/bindings";
  import { refusal, type Answer } from "../lib/refusal";
  import PasswordWorkspace, { type VaultSession } from "./PasswordWorkspace.svelte";

  let { profile }: { profile: string } = $props();
  let session = $state.raw<VaultSession | null>(null);
  let failed = $state(false);
  type Intent = Parameters<typeof commands.passwordSettings>[2];
  type Reply = Awaited<ReturnType<typeof request>>;

  async function request(owner: string, scope: string | null, action: Intent) {
    try {
      const reply = await commands.passwordSettings(owner, scope, action);
      return reply.status === "ok" ? reply.data : null;
    } catch {
      return null;
    }
  }

  /** Why a request did nothing, in words. */
  function why(reply: Reply) {
    return refusal(reply?.kind === "refused" ? reply.reason : "changed");
  }

  function connect(owner: string, scope: string): VaultSession {
    const send = (action: Intent) => request(owner, scope, action);
    async function generate() {
      const result = await send({ kind: "generate" });
      return result?.kind === "value" ? result.value : null;
    }
    async function copied(action: Intent): Promise<Answer> {
      const result = await send(action);
      return result?.kind === "copied"
        ? { value: m.vault_copied({ seconds: result.seconds }) }
        : { refused: why(result) };
    }
    const importLabel = m.onb_import_action() + " CSV";
    return {
      profile: owner,
      scope,
      back: m.ui_back(),
      loading: m.surface_loading(),
      labels: {
        title: m.menu_passwords(),
        summary: m.vault_summary({ profile: profiles.current()?.name ?? "" }),
        search: m.vault_search(),
        saved: m.resource_saved(),
        empty: m.vault_empty(),
        unavailable: m.vault_unavailable(),
        origin: m.permission_site(),
        username: m.page_request_sign_in_username(),
        note: m.work_note_text(),
        password: m.page_request_sign_in_password(),
        hidden: m.about_diagnostics_hide(),
        show: m.vault_show(),
        proving: m.vault_verifying(),
        cancelled: m.vault_refused_cancelled(),
        away: m.vault_refused_away(),
        protect: m.vault_protect(),
        copyName: m.vault_copy_name(),
        copied: m.preview_copied(),
        copyPassword: m.vault_copy_password(),
        add: m.action_add(),
        generator: m.vault_generator(),
        importLabel,
        exportLabel: m.vault_export(),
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
          failed: m.vault_refused_unavailable(),
          unchanged: m.vault_keep(),
          generated: m.vault_generated(),
        },
        generate,
        async update(_, id, note, replacement) {
          const result = await send({ kind: "edit", id, note, replacement });
          return result?.kind === "done" ? null : why(result);
        },
        async remove(_, id) {
          const result = await send({ kind: "delete", id });
          return result?.kind === "done" ? null : why(result);
        },
      },
      generate,
      addLabels: {
        title: m.vault_add(),
        site: m.permission_site(),
        username: m.page_request_sign_in_username(),
        password: m.page_request_sign_in_password(),
        note: m.work_note_text(),
        generate: m.vault_generate(),
        generated: m.vault_generated(),
        save: m.search_save(),
        cancel: m.action_cancel(),
        failed: m.vault_refused_unavailable(),
      },
      generatorLabels: {
        title: m.vault_generator(),
        another: m.vault_generator_another(),
        copy: m.vault_copy_password(),
        failed: m.vault_refused_unavailable(),
      },
      async add({ site, username, password, note }) {
        const result = await send({ kind: "add", site, username, password, note });
        return result?.kind === "done" ? null : why(result);
      },
      copyName: (username) =>
        navigator.clipboard.writeText(username).then(
          () => true,
          () => false,
        ),
      copy: (_, id) => copied({ kind: "copy", id }),
      copyNew: (value) => copied({ kind: "copy_new", value }),
      importLabels: {
        title: importLabel,
        select: m.vault_choose(),
        cancel: m.action_cancel(),
        importCount: (n) => m.onb_import_action() + " · " + n,
        added: m.vault_will_add(),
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
        return result?.kind === "value" ? { value: result.value } : { refused: why(result) };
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
      exportLabels: {
        title: m.vault_export_title(),
        body: m.vault_export_body({ profile: profiles.current()?.name ?? "" }),
        confirm: m.vault_export_apply(),
        cancel: m.action_cancel(),
      },
      async save() {
        const result = await send({ kind: "export" });
        if (result?.kind === "cancelled") return null;
        return result?.kind === "exported"
          ? { value: m.vault_export_done({ count: result.count }) }
          : { refused: why(result) };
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
