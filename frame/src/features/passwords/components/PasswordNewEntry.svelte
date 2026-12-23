<script module lang="ts">
  export type NewLogin = { site: string; username: string; password: string; note: string };
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import Button from "$shared/ui/Button";

  let {
    labels,
    generate,
    onsave,
    oncancel,
  }: {
    labels: {
      title: string;
      site: string;
      username: string;
      password: string;
      note: string;
      generate: string;
      generated: string;
      save: string;
      cancel: string;
      failed: string;
    };
    generate: () => Promise<string | null>;
    /** Says why it was not saved, or `null` once it was. */
    onsave: (login: NewLogin) => Promise<string | null>;
    oncancel: () => void;
  } = $props();

  const blank = (): NewLogin => ({ site: "", username: "", password: "", note: "" });
  let login = $state(blank());
  let generated = $state(false);
  let busy = $state(false);
  let failed = $state<string | null>(null);
  let first = $state<HTMLInputElement>();
  let alive = true;
  const complete = $derived(
    login.site.trim() !== "" && login.username.trim() !== "" && login.password !== "",
  );

  async function fresh() {
    if (busy) return;
    busy = true;
    failed = null;
    const value = await generate().catch(() => null);
    if (!alive) return;
    busy = false;
    if (value === null) failed = labels.failed;
    else {
      login.password = value;
      generated = true;
    }
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (busy || !complete) return;
    busy = true;
    failed = null;
    const refused = await onsave({ ...login, site: login.site.trim() }).catch(() => labels.failed);
    if (!alive) return;
    busy = false;
    failed = refused;
    if (refused === null) login = blank();
  }

  onMount(() => {
    first?.focus();
    return () => {
      alive = false;
      login = blank();
    };
  });
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key !== "Escape" || event.isComposing || event.defaultPrevented || busy) return;
    event.preventDefault();
    oncancel();
  }}
/>

<form class="new-entry" aria-label={labels.title} aria-busy={busy} onsubmit={save}>
  <h3>{labels.title}</h3>
  <label
    >{labels.site}<input
      bind:this={first}
      bind:value={login.site}
      maxlength="2048"
      inputmode="url"
      placeholder="https://example.com"
      autocomplete="off"
      spellcheck="false"
      disabled={busy}
    /></label
  >
  <label
    >{labels.username}<input
      bind:value={login.username}
      maxlength="512"
      autocomplete="off"
      spellcheck="false"
      disabled={busy}
    /></label
  >
  <label
    >{labels.password}<span class="with-button"
      ><input
        type="password"
        bind:value={login.password}
        maxlength="2048"
        autocomplete="new-password"
        oninput={() => (generated = false)}
        disabled={busy}
      /><Button disabled={busy} onclick={fresh}>{labels.generate}</Button></span
    ></label
  >
  {#if generated}<span class="quiet" role="status">{labels.generated}</span>{/if}
  <label
    >{labels.note}<textarea bind:value={login.note} maxlength="4096" rows="2" disabled={busy}
    ></textarea></label
  >
  {#if failed}<span class="failed" role="alert">{failed}</span>{/if}
  <div class="buttons">
    <Button variant="ghost" disabled={busy} onclick={oncancel}>{labels.cancel}</Button>
    <Button type="submit" variant="primary" disabled={busy || !complete}>{labels.save}</Button>
  </div>
</form>

<style>
  .new-entry,
  label {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }

  .new-entry {
    gap: 10px;
    padding: 14px;
    border: 1px solid var(--color-menu-separator);
    border-radius: var(--radius-row);
    background: var(--color-float);
    animation: enter var(--motion-page) var(--ease-emphasized) backwards;
  }

  h3 {
    margin: 0;
    font-weight: 620;
  }

  label {
    gap: 5px;
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  input,
  textarea {
    min-inline-size: 0;
    min-block-size: 34px;
    padding: 7px 10px;
    border: 0;
    border-radius: var(--radius-control);
    background: var(--color-fill);
    color: var(--color-text);
    font: inherit;
    font-size: var(--text-body);
  }

  textarea {
    resize: vertical;
  }

  :is(input, textarea):focus-visible {
    outline: 2px solid var(--color-accent);
    outline-offset: 1px;
  }

  .with-button,
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: 7px;
  }

  .with-button input {
    flex: 1 1 140px;
  }

  .buttons {
    justify-content: flex-end;
  }

  .quiet {
    color: var(--color-muted);
    font-size: var(--text-caption);
  }

  .failed {
    color: var(--color-danger);
  }

  @keyframes enter {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
</style>
