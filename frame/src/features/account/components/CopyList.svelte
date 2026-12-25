<!-- The copies on the Drive, one of which is chosen. -->
<script lang="ts">
  import type { AccountCopy } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import { when } from "../lib/format";

  let { copies, chosen = $bindable() }: { copies: AccountCopy[]; chosen: string } = $props();
  const uid = $props.id();
</script>

<fieldset>
  <legend>{m.account_from_copy()}</legend>
  {#each copies as copy (copy.file)}
    <label>
      <input type="radio" name={uid} value={copy.file} bind:group={chosen} />
      <span>
        <b
          >{copy.computer || "—"}{#if copy.here}
            <small>({m.account_this_computer()})</small>{/if}</b
        >
        <small>{when(copy.taken)}</small>
      </span>
    </label>
  {:else}
    <p role="status">{m.account_no_copies()}</p>
  {/each}
</fieldset>

<style>
  fieldset {
    max-height: min(320px, 40vh);
    margin: 0;
    padding: 0;
    overflow-y: auto;
    border: 0;
  }

  legend {
    position: absolute;
    clip-path: inset(50%);
  }

  label {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 6px;
    border-bottom: 1px solid var(--color-border);
    cursor: pointer;
  }

  label:last-child {
    border-bottom: 0;
  }

  input {
    accent-color: var(--color-accent);
  }

  span {
    display: grid;
    gap: 2px;
    min-width: 0;
  }

  b {
    font-size: var(--text-body);
    font-weight: 550;
    overflow-wrap: anywhere;
  }

  small,
  p {
    color: var(--color-muted);
    font-size: var(--text-label);
    font-weight: 400;
  }

  b small {
    margin-inline-start: 6px;
  }
</style>
