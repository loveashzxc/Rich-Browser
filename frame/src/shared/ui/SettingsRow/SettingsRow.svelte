<script lang="ts">
  import type { Snippet } from "svelte";
  let {
    title,
    description,
    children,
    settingId,
    lead,
  }: {
    title: string;
    description?: string;
    children: Snippet;
    settingId?: string;
    lead?: Snippet;
  } = $props();
</script>

<div class="ui-settings-row" data-setting={settingId}>
  {@render lead?.()}
  <div class="ui-settings-copy">
    <h3>{title}</h3>
    {#if description}<p>{description}</p>{/if}
  </div>
  <div class="ui-settings-control">{@render children()}</div>
</div>

<style>
  .ui-settings-row {
    position: relative;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 24px;
    box-sizing: border-box;
    min-height: var(--row-page);
    padding: 14px 18px;
  }

  /* Inset at the label, flush at the card's edge. A divider inset on both
     sides floats inside the card and breaks it into stacked tiles; held to
     the edge on one side it reads as one card with rows in it. */
  :global(.ui-settings-row) + .ui-settings-row::before {
    content: "";
    position: absolute;
    inset-inline: 16px 0;
    top: 0;
    height: 1px;
    background: var(--color-border);
  }

  /* Keeps the copy beside whatever leads the row. */
  .ui-settings-copy {
    min-width: 0;
    margin-inline-end: auto;
  }

  h3 {
    margin: 0;
    color: var(--color-text);
    font-size: var(--text-page-title);
    font-weight: 500;
    line-height: 19px;
    letter-spacing: -0.008em;
  }

  p {
    margin: 2px 0 0;
    font-size: var(--text-label);
    line-height: 1.5;
    color: var(--color-muted);
  }

  .ui-settings-control {
    flex: none;
    max-width: 58%;
  }
</style>
