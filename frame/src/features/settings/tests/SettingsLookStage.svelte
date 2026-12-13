<script lang="ts">
  import Settings from "../components/Settings.svelte";
  import SettingsNavigation from "../components/SettingsNavigation.svelte";
</script>

<!-- The settings window as the shell lays it out: the panel in the sidebar,
     the page beside it. -->
<div class="stage">
  <div class="browser-sidebar side"><SettingsNavigation /></div>
  <div class="page"><Settings /></div>
</div>

<style>
  .stage {
    position: fixed;
    inset: 86px 0 0;
    width: min(94%, 935px);
    height: min(calc(100% - 114px), 595px);
    margin: auto;
    border-radius: 21px;
    box-shadow:
      0 12px 40px -10px rgb(0 0 0 / 22%),
      0 0 0 1px var(--color-border);
    display: flex;
    overflow: hidden;
    background: var(--color-chrome);
  }

  .side {
    display: flex;
    flex-direction: column;
    inline-size: 235px;
  }

  .page {
    flex: 1;
    min-inline-size: 0;
    display: flex;
    flex-direction: column;
  }
</style>
