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

  /* From the labels to the end of the values' column. A border, not a filled
     pixel: between two screen pixels it keeps the thickness of the others. */
  :global(.ui-settings-row) + .ui-settings-row::before {
    content: "";
    position: absolute;
    inset-inline: 15px;
    top: 0;
    border-top: 1px solid var(--color-border);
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

  /* Every value stands in one column, whatever it says. */
  .ui-settings-control :global(.ui-select) {
    inline-size: 228px;
    max-inline-size: 100%;
    block-size: 32px;
    padding-inline: 12px;
    border-radius: var(--radius-panel-field);
    background: var(--color-fill-hover);
    font-size: 12.5px;
  }

  /* With no room beside the words, the value goes under them. */
  @container settings-group (width < 480px) {
    .ui-settings-row:has(:global(.ui-select)) {
      flex-wrap: wrap;
      gap: 8px 24px;
    }

    .ui-settings-row:has(:global(.ui-select)) .ui-settings-copy {
      flex: 1 0 60%;
    }

    .ui-settings-row:has(:global(.ui-select)) .ui-settings-control {
      flex: 0 1 100%;
      max-width: 100%;
    }
  }
</style>
