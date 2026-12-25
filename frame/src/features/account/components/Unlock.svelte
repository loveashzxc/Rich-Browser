<!-- Opening the account found on the Drive: its password or its code. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import { account } from "$domain/account";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Field from "$shared/ui/Field";
  import { say } from "../lib/troubles";

  let { left, ondone }: { left?: Snippet; ondone?: () => void } = $props();

  let code = $state(false);
  let secret = $state("");
  let shown = $state(false);
  let pending = $state(false);
  let error = $state("");

  async function open() {
    if (!secret.trim() || pending) return;
    pending = true;
    error = "";
    const trouble = account.troubleOf(await account.call({ kind: "unlock", secret, code }));
    pending = false;
    if (trouble) error = say(trouble);
    else {
      secret = "";
      ondone?.();
    }
  }
  function swap() {
    code = !code;
    secret = "";
    error = "";
  }
</script>

<p class="text">{code ? m.account_existing_code() : m.account_existing_password()}</p>
<form
  onsubmit={(event) => {
    event.preventDefault();
    void open();
  }}
>
  <Field
    label={code ? m.account_code() : m.account_field_password()}
    type={code || shown ? "text" : "password"}
    autocomplete="off"
    spellcheck="false"
    error={error || undefined}
    bind:value={secret}
  />
  <div class="row">
    <button type="button" class="link" onclick={swap}>
      {code ? m.account_remember() : m.account_forgot()}
    </button>
    {#if !code}<button type="button" class="link" onclick={() => (shown = !shown)}
        >{m.account_show()}</button
      >{/if}
  </div>
  <footer>
    <span class="left">{@render left?.()}</span>
    <Button type="submit" variant="primary" disabled={!secret.trim()} {pending}>
      {m.account_open_copy()}
    </Button>
  </footer>
</form>

<style>
  .text {
    margin: 0 0 14px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.6;
  }

  form {
    display: grid;
    gap: 10px;
  }

  .row {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }

  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--color-muted);
    font: inherit;
    font-size: var(--text-label);
    text-decoration: underline;
    cursor: pointer;
  }

  .link:focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    margin-block-start: 12px;
  }

  .left {
    margin-inline-end: auto;
  }
</style>
