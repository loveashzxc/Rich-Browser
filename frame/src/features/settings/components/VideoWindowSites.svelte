<script lang="ts">
  import * as m from "$shared/i18n/messages";
  import { preferences } from "$domain/preferences";
  import Button from "$shared/ui/Button";
  import SettingsGroup from "$shared/ui/SettingsGroup";

  const key = "tabs.video-window-off";
  let sites = $derived(preferences.value(key).split("\n").filter(Boolean));
</script>

{#if sites.length > 0}
  <SettingsGroup title={m.video_sites()} description={m.video_sites_help()}>
    <ul aria-label={m.video_sites()} data-setting={key}>
      {#each sites as site (site)}
        <li>
          <span>{site}</span><Button
            variant="ghost"
            disabled={preferences.saving()}
            aria-label={`${m.action_remove()} ${site}`}
            onclick={() =>
              void preferences.set(key, sites.filter((kept) => kept !== site).join("\n"))}
          >
            {m.action_remove()}
          </Button>
        </li>
      {/each}
    </ul>
  </SettingsGroup>
{/if}

<style>
  ul {
    margin: 0;
    padding: 8px 16px;
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    min-block-size: 36px;
  }

  span {
    overflow: hidden;
    font-size: var(--text-body);
    text-overflow: ellipsis;
  }
</style>
