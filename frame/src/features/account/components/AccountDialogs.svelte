<!-- The dialogs over the account page: the steps of turning it on, which Rust
     holds, and the questions the page itself asks. -->
<script module lang="ts">
  export type Question = "pick" | "wipe" | "out" | "password" | null;
</script>

<script lang="ts">
  import { account } from "$domain/account";
  import { holdChromeModal } from "$domain/surface";
  import type {
    AccountCopy,
    AccountReply,
    AccountTrouble,
    AccountView,
  } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import { Alert02Icon } from "@hugeicons/core-free-icons";
  import Button from "$shared/ui/Button";
  import ChromeDialog from "$shared/ui/ChromeDialog";
  import Icon from "$shared/ui/Icon";
  import { say } from "../lib/troubles";
  import CopyList from "./CopyList.svelte";
  import NewPassword from "./NewPassword.svelte";
  import RecoveryCode from "./RecoveryCode.svelte";
  import Restored from "./Restored.svelte";
  import Unlock from "./Unlock.svelte";

  let {
    view,
    question = $bindable(),
    onchanged,
  }: { view: AccountView; question: Question; onchanged: () => void } = $props();

  let pending = $state(false);
  let error = $state("");
  let copies = $state.raw<AccountCopy[] | null>(null);
  let chosen = $state("");
  /** Why what is here now could not be saved ahead of a restore. */
  let unsaved = $state<AccountTrouble | null>(null);
  /** The restore under way is the one that saves nothing first. */
  let without = $state(false);
  let restored = $state.raw<Extract<AccountReply, { kind: "restored" }> | null>(null);
  /** A code dialog the platform closed anyway is drawn again. */
  let reopen = $state(0);

  const step = $derived(view.step);
  const open = $derived(step.kind !== "idle" || question !== null);
  const title = $derived.by(() => {
    if (restored) return restored.partial ? m.account_partly_title() : m.account_ready_title();
    switch (step.kind) {
      case "waiting":
        return m.account_google_title();
      case "password":
        return step.existing ? m.account_existing_title() : m.account_new_password_title();
      case "code":
        return m.account_code_title();
      case "failed":
        return m.account_failed_title();
    }
    if (question === "pick") return m.account_pick_title();
    if (question === "wipe") return m.account_wipe_title();
    if (question === "out") return m.account_out_title();
    return m.account_change_title();
  });

  $effect(() => {
    if (question !== "pick") return;
    copies = null;
    chosen = "";
    unsaved = null;
    void account.call({ kind: "copies" }).then((reply) => {
      const trouble = account.troubleOf(reply);
      if (trouble) error = say(trouble);
      if (reply?.kind !== "copies") return;
      copies = reply.copies;
      chosen = reply.copies[0]?.file ?? "";
    });
  });

  function close() {
    // Nothing leaves a restore half done, and the code leaves only by "Done".
    if (restored) return;
    if (step.kind === "code") {
      reopen += 1;
      return;
    }
    if (pending) return;
    question = null;
    error = "";
    if (step.kind !== "idle") {
      account.stopReturning();
      void account.call({ kind: "cancel" });
    }
  }

  async function ask(work: () => Promise<AccountReply | null>, done?: () => void) {
    if (pending) return;
    pending = true;
    error = "";
    const trouble = account.troubleOf(await work());
    pending = false;
    if (trouble) error = say(trouble);
    else done?.();
  }

  const create = (password: string) => ask(() => account.call({ kind: "create", password }));
  const change = (password: string) =>
    ask(
      () => account.call({ kind: "change_password", password }),
      () => {
        question = null;
        onchanged();
      },
    );
  const leave = (kind: "sign_out" | "delete_all") =>
    ask(
      () => account.call({ kind }),
      () => (question = null),
    );
  const google = (external: boolean) => ask(() => account.signIn({ external, back: true }));

  async function restore(saveFirst: boolean) {
    await ask(async () => {
      without = !saveFirst;
      // Going without keeps the warning: nothing may promise to save now.
      if (saveFirst) unsaved = null;
      const summary = await account.call({ kind: "read", file: chosen });
      if (summary?.kind !== "summary") return summary;
      const reply = await account.call({
        kind: "restore",
        keep: summary.holds,
        save_first: saveFirst,
      });
      if (reply?.kind === "restored") restored = reply;
      if (reply?.kind === "save_failed") unsaved = reply.trouble;
      return reply;
    });
  }
</script>

{#key reopen}
  <ChromeDialog
    bind:open={() => open, (next) => !next && close()}
    hold={holdChromeModal}
    {title}
    width={step.kind === "code" ? 520 : 440}
  >
    <div class="body">
      {#if restored}
        <Restored {restored} />
      {:else if step.kind === "waiting"}
        <p class="step">{m.account_step({ step: 1 })}</p>
        <p>{m.account_google_text()}</p>
        <p role="status">{m.account_google_waiting()}</p>
        <div class="ways">
          <Button onclick={() => void google(false)}>{m.account_google_tab()}</Button>
          <Button onclick={() => void google(true)}>{m.account_google_browser()}</Button>
        </div>
        <footer>
          <span class="left"><Button onclick={close}>{m.account_cancel()}</Button></span>
        </footer>
      {:else if step.kind === "password" && step.existing}
        <Unlock>
          {#snippet left()}<Button onclick={close}>{m.account_cancel()}</Button>{/snippet}
        </Unlock>
      {:else if step.kind === "password"}
        <p class="step">{m.account_step({ step: 2 })}</p>
        <p>{m.account_new_password_text()}</p>
        <NewPassword {pending} error={error || undefined} onsubmit={create}>
          {#snippet left()}<Button onclick={close}>{m.account_back()}</Button>{/snippet}
        </NewPassword>
      {:else if step.kind === "code"}
        <p class="step">
          {step.replacing ? m.account_new_code_step() : m.account_step({ step: 3 })}
        </p>
        <p>{m.account_code_text()}</p>
        <RecoveryCode code={step.code} />
      {:else if step.kind === "failed"}
        <p role="alert">{say(step.trouble)}</p>
        <footer>
          <span class="left"><Button onclick={close}>{m.account_cancel()}</Button></span>
          <Button variant="primary" onclick={() => void google(false)}>
            {m.account_try_again()}
          </Button>
        </footer>
      {:else if question === "pick"}
        <p>{m.account_pick_text()}{unsaved ? "" : ` ${m.account_pick_first()}`}</p>
        {#if unsaved}
          <div class="warning" role="alert">
            <Icon icon={Alert02Icon} />
            <div><strong>{m.account_unsaved()}</strong> {say(unsaved)}</div>
          </div>
          <p class="caption">{m.account_choose_copy()}</p>
        {/if}
        {#if copies}<CopyList {copies} bind:chosen />{/if}
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        {#if pending}<p role="status">{m.account_going()}</p>{/if}
        <footer class="answers">
          <span class={[unsaved && "left"]}>
            <Button disabled={pending} onclick={close}>{m.account_cancel()}</Button>
          </span>
          <Button
            variant="primary"
            disabled={!chosen || pending}
            pending={pending && !without}
            onclick={() => void restore(true)}
          >
            {unsaved ? m.account_save_and_restore() : m.account_restore()}
          </Button>
        </footer>
        {#if unsaved}
          <div class="unsafe">
            <Button
              variant="ghost"
              disabled={pending}
              pending={pending && without}
              onclick={() => void restore(false)}
            >
              {m.account_restore_unsaved()}
            </Button>
          </div>
        {/if}
      {:else if question === "wipe"}
        <p>{m.account_wipe_text()}</p>
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        <footer>
          <Button disabled={pending} onclick={close}>{m.account_keep_them()}</Button>
          <Button variant="danger" {pending} onclick={() => void leave("delete_all")}>
            {m.account_delete_forever()}
          </Button>
        </footer>
      {:else if question === "out"}
        <p>{m.account_out_text()}</p>
        {#if error}<p class="error" role="alert">{error}</p>{/if}
        <footer>
          <Button disabled={pending} onclick={close}>{m.account_cancel()}</Button>
          <Button variant="primary" {pending} onclick={() => void leave("sign_out")}>
            {m.account_sign_out()}
          </Button>
        </footer>
      {:else if question === "password"}
        <p>{m.account_new_password_text()}</p>
        <NewPassword {pending} error={error || undefined} onsubmit={change}>
          {#snippet left()}<Button onclick={close}>{m.account_cancel()}</Button>{/snippet}
        </NewPassword>
      {/if}
    </div>
  </ChromeDialog>
{/key}

<style>
  .body {
    margin-block-start: 12px;
  }

  p {
    margin: 0 0 14px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.6;
  }

  .step {
    margin-block-end: 4px;
  }

  .error {
    color: var(--color-danger);
  }

  .ways {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .left {
    margin-inline-end: auto;
  }

  .answers {
    flex-wrap: wrap;
  }

  .warning {
    display: flex;
    gap: 10px;
    margin-block-end: 14px;
    padding: 12px 14px;
    border-radius: var(--radius-control);
    background: color-mix(in srgb, var(--color-danger) 14%, transparent);
    font-size: var(--text-label);
    line-height: 1.6;
  }

  .warning :global(svg) {
    flex: none;
    margin-block-start: 2px;
    color: var(--color-danger);
  }

  .warning strong {
    display: block;
    color: var(--color-danger);
  }

  .caption {
    margin-block-end: 4px;
  }

  /* Its own row, and quiet: going without a copy is the lesser way. */
  .unsafe {
    display: flex;
    justify-content: center;
    margin-block-start: 8px;
  }

  .unsafe :global(.ui-button.ui-control) {
    color: var(--color-danger);
  }
</style>
