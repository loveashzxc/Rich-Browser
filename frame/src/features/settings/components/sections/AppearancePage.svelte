<script lang="ts">
  import { fields } from "../../lib/catalog";
  import Studio from "../appearance/Studio.svelte";
  import PreferenceSelect from "../PreferenceSelect.svelte";
  import ZoomLevels from "../ZoomLevels.svelte";
  import ThemeGallery from "../appearance/ThemeGallery.svelte";
  import ThemeColors from "../appearance/ThemeColors.svelte";
  import FontPicker from "../appearance/FontPicker.svelte";
  import { createThemeEditor } from "../../lib/theme-editor.svelte";
  import { codeFonts, installedCodeFonts } from "../../lib/code-fonts";
  import * as m from "$shared/i18n/messages";
  import { preferences } from "$domain/preferences";
  import type { Mode } from "$domain/appearance";
  import Select from "$shared/ui/Select";
  import Switch from "$shared/ui/Switch";
  import Slider from "$shared/ui/Slider";
  import ColorWindow from "$shared/ui/ColorWell/ColorWindow.svelte";
  import { palette } from "$domain/appearance";
  import SegmentedControl from "$shared/ui/SegmentedControl";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import { onDestroy, onMount } from "svelte";
  import {
    Bookmark02Icon,
    Download04Icon,
    Key01Icon,
    ListViewIcon,
    PuzzleIcon,
  } from "@hugeicons/core-free-icons";
  import Icon from "$shared/ui/Icon";
  import { IS_WINDOWS } from "$shared/platform";

  const editor = createThemeEditor();
  onDestroy(() => editor.dispose());

  // Read from the root as the page is created, so its first frame is
  // already in the window's mode and material.
  const root = document.documentElement;
  const rootMode = (): Mode => (root.dataset.theme === "light" ? "light" : "dark");
  let material = $state(root.dataset.material ?? "none");
  let windowMode = $state<Mode>(rootMode());
  // Colours are edited for one mode at a time; it starts as the window's.
  let mode = $state<Mode>(rootMode());
  let installed = $state<string[]>([]);
  onMount(() => {
    const update = () => {
      material = root.dataset.material ?? "none";
      const next = rootMode();
      if (next !== windowMode) mode = next;
      windowMode = next;
    };
    update();
    installed = installedCodeFonts();
    const observer = new MutationObserver(update);
    observer.observe(root, { attributes: true, attributeFilter: ["data-material", "data-theme"] });
    return () => observer.disconnect();
  });

  // A material choice the system cannot install right now (the control
  // itself lives in the Studio above) still says what is showing instead.
  let fallback = $derived.by(() => {
    const chosen = preferences.value("ui.material");
    return chosen !== "auto" && material !== "" && chosen !== material;
  });
  const materials: Record<string, () => string> = {
    liquid_glass: m.settings_material_glass,
    vibrancy: m.settings_material_vibrancy,
    acrylic: m.settings_material_acrylic,
    mica: m.settings_material_mica,
    mica_alt: m.settings_material_mica_alt,
    none: m.settings_material_solid,
  };

  // The tint is shown as it is dragged and written once it rests. Windows
  // tints with the theme on its own, so there it is not offered.
  let tintDraft = $state<number | null>(null);
  let tint = $derived(tintDraft ?? Number(preferences.value("ui.window-tint")));
  let tintTimer: ReturnType<typeof setTimeout> | null = null;
  function writeTint() {
    if (tintTimer !== null) clearTimeout(tintTimer);
    tintTimer = null;
    if (tintDraft === null) return;
    const next = String(tintDraft);
    void preferences.set("ui.window-tint", next).finally(() => {
      if (tintTimer === null) tintDraft = null;
    });
  }
  function dragTint(value: number) {
    tintDraft = value;
    if (tintTimer !== null) clearTimeout(tintTimer);
    tintTimer = setTimeout(writeTint, 400);
  }
  onDestroy(writeTint);

  // The ready colours, in the order and names the list gives them.
  let accentOptions = $derived(
    fields["appearance.accent"].options.map(({ value, label }) =>
      value === "own"
        ? { value, label: m.look_accent_pick(), short: label(), apart: true }
        : { value, label: label() },
    ),
  );
  const ready = fields["appearance.accent"].options.filter(
    ({ value }) => value !== "auto" && value !== "own",
  );
  let swatches = $derived(
    ready.map(({ value, label }) => ({
      label: label(),
      value: palette.chosenAccent(editor.current, value)[windowMode],
    })),
  );
  /** The colour an option stands for; none for one's own not yet chosen. */
  function accentOf(value: string): string | null {
    if (value === "own") return editor.accent.id === "own" ? editor.accent[windowMode] : null;
    if (value === "auto") return palette.withoutKeptAccent(editor.current)[windowMode].accent;
    return palette.chosenAccent(editor.current, value)[windowMode];
  }

  let accentAnchor = $state<HTMLElement>();
  let restoreAccent = $state<(() => void) | null>(null);
  function ownAccent() {
    restoreAccent = editor.keepAccent();
    if (editor.accent.id !== "own") editor.setAccent(editor.accent[windowMode]);
  }

  const toolbarButtons = [
    { name: "passwords", icon: Key01Icon, label: m.menu_passwords },
    { name: "extensions", icon: PuzzleIcon, label: m.section_extensions },
    { name: "bookmarks", icon: Bookmark02Icon, label: m.tool_bookmarks },
    { name: "downloads", icon: Download04Icon, label: m.menu_downloads },
    { name: "tabs", icon: ListViewIcon, label: m.open_tabs },
  ] as const;

  let codeFontOptions = $derived([
    { value: "system", label: m.look_code_system() },
    ...codeFonts
      .filter(({ id }) => installed.includes(id) || preferences.value("ui.code-font") === id)
      .map(({ id, family }) => ({ value: id, label: family })),
  ]);
</script>

<Studio />

<SettingsGroup title={m.look_theme()} description={m.look_theme_desc()}>
  <ThemeGallery {editor} {mode} />
</SettingsGroup>

<SettingsGroup title={m.look_colors()}>
  <SettingsRow
    settingId="appearance.accent"
    title={m.look_accent()}
    description={m.look_accent_desc()}
  >
    <div bind:this={accentAnchor}>
      <Select
        label={m.look_accent()}
        labelHidden
        value={editor.accent.id}
        disabled={preferences.saving()}
        options={accentOptions}
        onchange={(value) => (value === "own" ? ownAccent() : editor.setAccent(value))}
        onreselect={(value) => {
          if (value === "own") ownAccent();
        }}
      >
        {#snippet lead(value)}
          <span
            class="accent-sample"
            data-own={accentOf(value) === null || undefined}
            style:background-color={accentOf(value)}
          ></span>
        {/snippet}
      </Select>
      {#if restoreAccent}
        <ColorWindow
          anchor={accentAnchor!.querySelector("button")!}
          value={editor.accent[windowMode]}
          {swatches}
          change={(hex) => editor.setAccent(hex)}
          restore={restoreAccent}
          close={() => (restoreAccent = null)}
        />
      {/if}
    </div>
  </SettingsRow>
  <ThemeColors {editor} bind:mode {swatches} />
</SettingsGroup>

<SettingsGroup title={m.look_window()}>
  {#if fallback}
    <SettingsRow
      title={m.settings_material()}
      description={m.settings_material_fallback({ material: materials[material]?.() ?? "" })}
      ><span></span></SettingsRow
    >
  {/if}
  {#if !IS_WINDOWS && material !== "none" && material !== ""}
    <SettingsRow settingId="appearance.tint" title={m.look_tint()} description={m.look_tint_desc()}>
      <div class="slider">
        <Slider
          label={m.look_tint()}
          slim
          value={tint}
          format={(value) => `${value}%`}
          onchange={dragTint}
          oncommit={(value) => {
            tintDraft = value;
            writeTint();
          }}
        />
      </div>
    </SettingsRow>
  {/if}
  <SettingsRow
    settingId="appearance.sidebar"
    title={m.settings_sidebar()}
    description={m.settings_sidebar_desc()}
  >
    <Select
      label={m.settings_sidebar()}
      labelHidden
      value={preferences.value("sidebar.mode")}
      disabled={preferences.saving()}
      options={[
        { value: "default", label: m.settings_expanded() },
        IS_WINDOWS
          ? { value: "compact", label: m.settings_compact() }
          : { value: "hidden", label: m.settings_hidden() },
      ]}
      onchange={(v) => void preferences.set("sidebar.mode", v)}
    />
  </SettingsRow>
</SettingsGroup>

<SettingsGroup title={m.look_top_buttons()} description={m.look_top_buttons_desc()}>
  {#each toolbarButtons as { name, icon, label }, at (name)}
    <SettingsRow settingId={at === 0 ? "appearance.buttons" : undefined} title={label()}>
      {#snippet lead()}<span class="button-glyph" aria-hidden="true"><Icon {icon} size={16} /></span
        >{/snippet}
      <Switch
        label={label()}
        labelHidden
        checked={preferences.value(`ui.button-${name}`) !== "false"}
        disabled={preferences.saving()}
        onchange={(value) => void preferences.set(`ui.button-${name}`, String(value))}
      />
    </SettingsRow>
  {/each}
</SettingsGroup>

<SettingsGroup title={m.look_typography()}>
  <FontPicker />
  <SettingsRow
    settingId="appearance.font-size"
    title={m.look_size()}
    description={m.look_size_desc()}
  >
    <SegmentedControl
      label={m.look_size()}
      size="compact"
      value={preferences.value("ui.font-size")}
      disabled={preferences.saving()}
      options={[
        { value: "13", label: "13" },
        { value: "14", label: "14" },
        { value: "15", label: "15" },
      ]}
      onchange={(v) => void preferences.set("ui.font-size", v)}
    />
  </SettingsRow>
  <SettingsRow
    settingId="appearance.code-font"
    title={m.look_code_font()}
    description={m.look_code_font_desc()}
  >
    <Select
      label={m.look_code_font()}
      labelHidden
      value={preferences.value("ui.code-font")}
      disabled={preferences.saving()}
      options={codeFontOptions}
      onchange={(v) => void preferences.set("ui.code-font", v)}
    />
  </SettingsRow>
</SettingsGroup>

<SettingsGroup title={m.settings_zoom()}>
  <PreferenceSelect id="appearance.zoom" preference="zoom.default" />
  <ZoomLevels />
</SettingsGroup>

<SettingsGroup title={m.look_advanced()}>
  <SettingsRow
    settingId="appearance.motion"
    title={m.settings_reduce_motion()}
    description={m.settings_reduce_motion_desc()}
    ><Switch
      label={m.settings_reduce_motion()}
      labelHidden
      checked={preferences.value("ui.reduce-motion") === "true"}
      disabled={preferences.saving()}
      onchange={(v) => void preferences.set("ui.reduce-motion", String(v))}
    /></SettingsRow
  >
</SettingsGroup>

<style>
  .button-glyph {
    display: grid;
    flex: none;
    margin-inline-end: -10px;
    color: var(--color-muted);
  }

  /* The list is drawn outside this page's own elements. */
  :global(.accent-sample) {
    display: block;
    inline-size: 13px;
    block-size: 13px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 1px var(--color-border);
  }

  :global(.accent-sample[data-own]) {
    /* stylelint-disable-next-line declaration-property-value-disallowed-list -- any colour at all, literal by job. */
    background: conic-gradient(#f0656a, #e8c04a, #55c58a, #45bfd0, #5b7fe8, #a96ae0, #f0656a);
  }

  .slider {
    width: 240px;
  }
</style>
