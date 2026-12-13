<svelte:options runes={true} />

<script lang="ts">
  import LanguageRow from "../LanguageRow.svelte";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import * as m from "$shared/i18n/messages";
</script>

<SettingsGroup title={m.section_languages()}><LanguageRow /></SettingsGroup>
