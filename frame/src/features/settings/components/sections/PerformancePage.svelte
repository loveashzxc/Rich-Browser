<script lang="ts">
  import { preferences } from "$domain/preferences";
  import * as m from "$shared/i18n/messages";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Select from "$shared/ui/Select";
  import PreferenceSwitch from "../PreferenceSwitch.svelte";
  import PreferenceSelect from "../PreferenceSelect.svelte";
  import PerformanceExceptions from "../PerformanceExceptions.svelte";
  import { fields } from "../../lib/catalog";

  const memoryField = fields["performance.memory"];
  const memoryOptions = memoryField.options.map((option) => ({
    value: option.value,
    label: option.label(),
  }));
  /** The discard delay each mode carries. Written first, so the mode's own
   *  write lands last and the pair loads coherently. */
  const MODE_AFTER: Record<string, string> = {
    "save-memory": "10",
    balanced: "30",
    "keep-ready": "60",
  };

  async function setMode(value: string) {
    const after = MODE_AFTER[value];
    const previousAfter = preferences.value("performance.after");
    const writesAfter = Boolean(after) && previousAfter !== after;
    if (writesAfter) {
      await preferences.set("performance.after", after as string);
      // set() reports failure through saveFailed(), not a rejection. A
      // failed delay write keeps the old pair: writing the mode now would
      // load the new preset with the user's old delay silently overriding it.
      if (preferences.saveFailed()) return;
    }
    await preferences.set("performance.memory", value);
    if (writesAfter && preferences.saveFailed()) {
      // The mode did not land; give the user their delay back instead of
      // leaving the new mode's delay paired with the old mode.
      await preferences.set("performance.after", previousAfter);
    }
  }
</script>

<SettingsGroup title={m.settings_sleeping_tabs()}
  ><PreferenceSwitch id="performance.sleep" preference="performance.sleep" /><PreferenceSelect
    id="performance.after"
    preference="performance.after"
  /></SettingsGroup
><SettingsGroup title={m.settings_resource_policy()}
  ><SettingsRow
    settingId="performance.memory"
    title={memoryField.label()}
    description={memoryField.description()}
    ><Select
      label={memoryField.label()}
      labelHidden
      value={preferences.value("performance.memory")}
      disabled={preferences.saving()}
      options={memoryOptions}
      onchange={(value) => void setMode(value)}
    /></SettingsRow
  ></SettingsGroup
>
<SettingsGroup
  title={m.pref_performance_exceptions()}
  description={m.pref_performance_exceptions_help()}
>
  <PerformanceExceptions />
</SettingsGroup>
