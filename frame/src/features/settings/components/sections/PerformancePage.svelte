<script lang="ts">
  import { preferences } from "$domain/preferences";
  import * as m from "$shared/i18n/messages";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Select from "$shared/ui/Select";
  import Switch from "$shared/ui/Switch";
  import Button from "$shared/ui/Button";
  import PreferenceSwitch from "../PreferenceSwitch.svelte";
  import PreferenceSelect from "../PreferenceSelect.svelte";
  import PerformanceExceptions from "../PerformanceExceptions.svelte";
  import { fields } from "../../lib/catalog";

  const memoryField = fields["performance.memory"];
  const memoryOptions = memoryField.options.map((option) => ({
    value: option.value,
    label: option.label(),
  }));
  /** The discard delay each preset carries. Mode and delay persist as one
   *  atomic pair, so maintenance never sees the new mode with the old
   *  delay (or the reverse), even transiently. Custom carries its own
   *  record instead. */
  const MODE_AFTER: Record<string, string> = {
    "save-memory": "10",
    auto: "30",
    balanced: "30",
    "keep-ready": "60",
  };

  const CUSTOM_DEFAULT = "5,30,2,24,1,256,3";
  type CustomParams = {
    suspend: string;
    discard: string;
    warm: string;
    limit: string;
    spare: boolean;
    heavy: string;
    heavyGrace: string;
  };
  const CUSTOM_DEFAULT_PARAMS: CustomParams = {
    suspend: "5",
    discard: "30",
    warm: "2",
    limit: "24",
    spare: true,
    heavy: "256",
    heavyGrace: "3",
  };

  function parseCustom(value: string): CustomParams {
    const parts = value.split(",");
    if (parts.length !== 7) return { ...CUSTOM_DEFAULT_PARAMS };
    const [
      suspend = "5",
      discard = "30",
      warm = "2",
      limit = "24",
      spare = "1",
      heavy = "256",
      heavyGrace = "3",
    ] = parts;
    return { suspend, discard, warm, limit, spare: spare === "1", heavy, heavyGrace };
  }
  function encodeCustom(params: CustomParams): string {
    return [
      params.suspend,
      params.discard,
      params.warm,
      params.limit,
      params.spare ? "1" : "0",
      params.heavy,
      params.heavyGrace,
    ].join(",");
  }

  const custom = $derived(parseCustom(preferences.value("performance.custom")));
  const isCustom = $derived(preferences.value("performance.memory") === "custom");

  const minuteOptions = (values: string[]) =>
    values.map((value) => ({
      value,
      label:
        value === "1"
          ? m.pref_minutes_1()
          : value === "2"
            ? m.pref_minutes_2()
            : value === "3"
              ? m.pref_minutes_3()
              : value === "5"
                ? m.pref_performance_after_option_0()
                : value === "10"
                  ? m.pref_performance_after_option_4()
                  : value === "15"
                    ? m.pref_performance_after_option_1()
                    : value === "30"
                      ? m.pref_performance_after_option_2()
                      : m.pref_performance_after_option_3(),
    }));

  async function setCustom(patch: Partial<CustomParams>) {
    const next = { ...custom, ...patch };
    await preferences.setPerformanceMode("custom", next.discard, encodeCustom(next));
  }

  async function setMode(value: string) {
    if (value === "custom") {
      await setCustom({});
      return;
    }
    const after = MODE_AFTER[value];
    if (!after) return;
    await preferences.setPerformanceMode(value, after);
  }
</script>

<SettingsGroup title={m.settings_sleeping_tabs()}
  ><PreferenceSwitch
    id="performance.sleep"
    preference="performance.sleep"
  />{#if !isCustom}<PreferenceSelect
      id="performance.after"
      preference="performance.after"
    />{/if}</SettingsGroup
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
>{#if isCustom}
  <SettingsGroup title={m.pref_custom_title()}
    ><SettingsRow settingId="performance.custom.suspend" title={m.pref_custom_suspend()}
      ><Select
        label={m.pref_custom_suspend()}
        labelHidden
        value={custom.suspend}
        disabled={preferences.saving()}
        options={minuteOptions(["1", "2", "5", "10", "30"])}
        onchange={(value) => void setCustom({ suspend: value })}
      /></SettingsRow
    ><SettingsRow settingId="performance.custom.discard" title={m.pref_performance_after()}
      ><Select
        label={m.pref_performance_after()}
        labelHidden
        value={custom.discard}
        disabled={preferences.saving()}
        options={minuteOptions(["5", "10", "15", "30", "60"])}
        onchange={(value) => void setCustom({ discard: value })}
      /></SettingsRow
    ><SettingsRow settingId="performance.custom.warm" title={m.pref_custom_warm()}
      ><Select
        label={m.pref_custom_warm()}
        labelHidden
        value={custom.warm}
        disabled={preferences.saving()}
        options={["0", "1", "2", "3", "5", "8", "10"].map((value) => ({ value, label: value }))}
        onchange={(value) => void setCustom({ warm: value })}
      /></SettingsRow
    ><SettingsRow settingId="performance.custom.limit" title={m.pref_custom_limit()}
      ><Select
        label={m.pref_custom_limit()}
        labelHidden
        value={custom.limit}
        disabled={preferences.saving()}
        options={["8", "12", "16", "24", "32", "40"].map((value) => ({ value, label: value }))}
        onchange={(value) => void setCustom({ limit: value })}
      /></SettingsRow
    ><SettingsRow settingId="performance.custom.spare" title={m.pref_custom_spare()}
      ><Switch
        label={m.pref_custom_spare()}
        labelHidden
        checked={custom.spare}
        disabled={preferences.saving()}
        onchange={(value) => void setCustom({ spare: value })}
      /></SettingsRow
    ><SettingsRow settingId="performance.custom.heavy" title={m.pref_custom_heavy()}
      ><Select
        label={m.pref_custom_heavy()}
        labelHidden
        value={custom.heavy}
        disabled={preferences.saving()}
        options={["64", "128", "256", "512", "1024"].map((value) => ({
          value,
          label: `${value} MiB`,
        }))}
        onchange={(value) => void setCustom({ heavy: value })}
      /></SettingsRow
    ><SettingsRow settingId="performance.custom.heavyGrace" title={m.pref_custom_heavy_grace()}
      ><Select
        label={m.pref_custom_heavy_grace()}
        labelHidden
        value={custom.heavyGrace}
        disabled={preferences.saving()}
        options={minuteOptions(["1", "3", "5", "10", "30"])}
        onchange={(value) => void setCustom({ heavyGrace: value })}
      /></SettingsRow
    ><SettingsRow settingId="performance.custom.reset" title={m.pref_custom_reset()}
      ><Button
        size="compact"
        variant="secondary"
        disabled={preferences.saving()}
        onclick={() => void preferences.setPerformanceMode("custom", "30", CUSTOM_DEFAULT)}
      >
        {m.pref_custom_reset()}
      </Button></SettingsRow
    ></SettingsGroup
  >
{/if}
<SettingsGroup
  title={m.pref_performance_exceptions()}
  description={m.pref_performance_exceptions_help()}
>
  <PerformanceExceptions />
</SettingsGroup>
