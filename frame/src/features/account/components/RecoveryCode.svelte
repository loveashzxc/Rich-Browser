<!-- The recovery code, shown once, with the ways to keep it. -->
<script lang="ts">
  import { account } from "$domain/account";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Checkbox from "$shared/ui/Checkbox";
  import Icon from "$shared/ui/Icon";
  import { Copy01Icon, Download04Icon } from "@hugeicons/core-free-icons";

  let { code }: { code: string } = $props();

  let copied = $state(false);
  let filed = $state<"elsewhere" | "system" | null>(null);
  let kept = $state(false);
  let pending = $state(false);

  async function copy() {
    copied = (await account.call({ kind: "copy_code" }))?.kind === "copied";
  }
  async function file() {
    const reply = await account.call({ kind: "save_code" });
    if (reply?.kind === "saved") filed = reply.on_system_drive ? "system" : "elsewhere";
  }
  async function done() {
    if (pending) return;
    pending = true;
    await account.call({ kind: "confirm" });
    pending = false;
  }
</script>

<div class="code" aria-label={m.account_code()} role="group">
  {#each code.split("-") as group, at (at)}<span>{group}</span>{/each}
</div>
<div class="ways">
  <Button onclick={copy}>
    <Icon icon={Copy01Icon} size={15} />{copied ? m.account_copied() : m.account_copy_code()}
  </Button>
  <Button onclick={file}>
    <Icon icon={Download04Icon} size={15} />{filed ? m.account_filed() : m.account_to_file()}
  </Button>
</div>
{#if filed === "system"}<p class="warn" role="status">{m.account_filed_system()}</p>{/if}
<Checkbox label={m.account_kept_elsewhere()} checked={kept} onchange={(value) => (kept = value)} />
<footer>
  <Button variant="primary" disabled={!kept} {pending} onclick={done}>{m.account_done()}</Button>
</footer>

<style>
  .code {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 10px;
    padding: 16px;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-card);
    background: var(--color-surface);
    font-family: var(--font-mono);
    font-size: 17px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-align: center;
    user-select: text;
  }

  .ways {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-block: 12px;
  }

  .warn {
    margin: 0 0 12px;
    color: var(--color-danger);
    font-size: var(--text-label);
    line-height: 1.5;
  }

  footer {
    display: flex;
    justify-content: flex-end;
    margin-block-start: 20px;
  }
</style>
