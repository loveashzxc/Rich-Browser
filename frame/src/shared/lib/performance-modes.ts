import * as m from "$shared/i18n/messages";

/** The performance presets in the approved panel's order, each with the
 *  discard delay it carries atomically (the same pairs the Performance
 *  settings page writes). */
export const PANEL_MODES = [
  { value: "save-memory", label: m.pref_performance_memory_option_1, after: "10" },
  { value: "balanced", label: m.pref_performance_memory_option_0, after: "30" },
  { value: "keep-ready", label: m.pref_performance_memory_option_2, after: "60" },
  { value: "auto", label: m.pref_performance_memory_option_3, after: "30" },
  { value: "custom", label: m.pref_performance_memory_option_4, after: "30" },
] as const;

export const CUSTOM_DEFAULT = "5,30,2,24,1,256,3";

export function modeLabel(value: string): string {
  return PANEL_MODES.find((mode) => mode.value === value)?.label() ?? value;
}
