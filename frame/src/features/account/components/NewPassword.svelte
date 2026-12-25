<!-- A new encryption password, typed twice. -->
<script lang="ts">
  import type { Snippet } from "svelte";
  import Button from "$shared/ui/Button";
  import Checkbox from "$shared/ui/Checkbox";
  import Field from "$shared/ui/Field";
  import * as m from "$shared/i18n/messages";
  import { MIN_PASSWORD, strength } from "../lib/format";

  let {
    pending = false,
    error,
    left,
    onsubmit,
  }: {
    pending?: boolean;
    error?: string;
    left: Snippet;
    onsubmit: (password: string) => void;
  } = $props();

  let first = $state("");
  let second = $state("");
  let shown = $state(false);
  const power = $derived(strength(first));
  const note = $derived(
    !first
      ? m.account_hint()
      : power < 0.6
        ? m.account_more({ count: MIN_PASSWORD - [...first].length })
        : power < 1
          ? m.account_fair()
          : m.account_strong(),
  );
  // Silent while the second field is still on its way to matching.
  const differs = $derived(second !== "" && first !== second && !first.startsWith(second));
  const ready = $derived(power >= 0.6 && first === second);
</script>

<form
  onsubmit={(event) => {
    event.preventDefault();
    if (ready && !pending) onsubmit(first);
  }}
>
  <Field
    label={m.account_field_password()}
    type={shown ? "text" : "password"}
    autocomplete="new-password"
    spellcheck="false"
    bind:value={first}
  />
  <div class="power" style:--power={power} data-level={power}><i></i></div>
  <p class="note" role="status">{note}</p>
  <Field
    label={m.account_field_again()}
    type={shown ? "text" : "password"}
    autocomplete="new-password"
    spellcheck="false"
    error={differs ? m.account_mismatch() : undefined}
    bind:value={second}
  />
  <Checkbox label={m.account_show()} checked={shown} onchange={(value) => (shown = value)} />
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <footer>
    <span class="left">{@render left()}</span>
    <Button type="submit" variant="primary" disabled={!ready} {pending}>
      {m.account_continue()}
    </Button>
  </footer>
</form>

<style>
  form {
    display: grid;
    gap: 10px;
  }

  .power {
    height: 3px;
    border-radius: 2px;
    background: var(--color-border);
    overflow: hidden;
  }

  .power i {
    display: block;
    height: 100%;
    background: var(--color-danger);
    transform: scaleX(var(--power));
    transform-origin: left;
    transition: transform var(--motion-base) var(--ease-out);
  }

  .power[data-level="0.6"] i {
    background: var(--color-warning);
  }

  .power[data-level="1"] i {
    background: var(--color-success);
  }

  .note,
  .error {
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .error {
    color: var(--color-danger);
  }

  .left {
    margin-inline-end: auto;
  }

  @media (prefers-reduced-motion: reduce) {
    .power i {
      transition: none;
    }
  }
</style>
