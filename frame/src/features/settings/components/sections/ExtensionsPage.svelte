<script lang="ts">
  import { surface as browserPage } from "$domain/surface";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
</script>

<SettingsGroup title={m.section_extensions()}>
  <SettingsRow title={m.webext_page_title()} description={m.section_extensions_description()}>
    <Button variant="secondary" onclick={() => void browserPage.open("extensions")}>
      {m.webext_manage()}
    </Button>
  </SettingsRow>
</SettingsGroup>
