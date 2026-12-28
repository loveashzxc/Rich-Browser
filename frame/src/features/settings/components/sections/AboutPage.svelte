<script lang="ts">
  import { onMount } from "svelte";
  import * as m from "$shared/i18n/messages";
  import { commands, type AboutInfo } from "$shared/ipc/bindings";
  import { preferences } from "$domain/preferences";
  import { runtime } from "$domain/runtime";
  import { systemUpdateTarget } from "$domain/updates";
  import { keymap } from "$domain/keymap";
  import * as notices from "$session/notice.svelte";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import ReleaseSettings from "../ReleaseSettings.svelte";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Button from "$shared/ui/Button";

  let about = $state<AboutInfo | null>(null);
  let confirming = $state(false);
  let resetting = $state(false);
  let outcome = $state<"done" | "failed" | null>(null);
  let report = $state<string | null>(null);
  let reviewing = $state(false);
  let reading = $state<"copy" | "review" | null>(null);
  let licensing = $state(false);

  /** What the build carries and where each licence is read in full. The
   *  files and headers in the source stay as they are; these are links. */
  const licenses = [
    { name: "Zephium", terms: "MPL 2.0", url: "https://www.mozilla.org/MPL/2.0/" },
    {
      name: "EasyList",
      terms: "CC BY-SA 3.0",
      url: "https://creativecommons.org/licenses/by-sa/3.0/",
    },
    { name: "uAssets", terms: "GPL-3.0", url: "https://www.gnu.org/licenses/gpl-3.0.html" },
  ];
  const sourceUrl = "https://github.com/loveashzxc/Rich-Browser";
  let copyOutcome = $state<"failed" | "blocked" | null>(null);

  onMount(() => {
    let live = true;
    void commands
      .aboutInfo()
      .then((info) => {
        if (live) about = info;
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  let platform = $derived(about ? m.about_platform({ os: about.os, arch: about.arch }) : "");

  let restart = $derived(
    runtime.status().restart_required ? (runtime.status().restart_reason ?? null) : null,
  );
  let security = $derived(systemUpdateTarget(runtime.status().security_advisories));

  const readReport = () => commands.diagnosticsReport().catch(() => null);

  /** The clipboard is written inside the click, with the text still to come:
   *  WebKit refuses a write that waits for the native read first. */
  async function copyDiagnostics() {
    reading = "copy";
    copyOutcome = null;
    const read = readReport();
    let copied = false;
    try {
      const plain = read.then((text) => {
        if (text === null) throw new Error("unavailable");
        return new Blob([text], { type: "text/plain" });
      });
      await navigator.clipboard.write([new ClipboardItem({ "text/plain": plain })]);
      copied = true;
    } catch {
      // Tried again below, as text, once the report is in hand.
    }
    const text = await read;
    reading = null;
    if (text === null) {
      copyOutcome = "failed";
      return;
    }
    report = text;
    if (!copied) {
      copied = await navigator.clipboard.writeText(text).then(
        () => true,
        () => false,
      );
    }
    if (copied) {
      notices.show(m.about_diagnostics_copied());
    } else {
      copyOutcome = "blocked";
      reviewing = true;
    }
  }

  async function toggleReview() {
    if (reviewing) {
      reviewing = false;
      return;
    }
    reading = "review";
    copyOutcome = null;
    const text = await readReport();
    reading = null;
    if (text === null) {
      copyOutcome = "failed";
      return;
    }
    report = text;
    reviewing = true;
  }

  async function reset() {
    resetting = true;
    outcome = null;
    const settled = await preferences.resetAll();
    const shortcuts = await keymap.reset(null);
    resetting = false;
    confirming = false;
    outcome = settled && shortcuts ? "done" : "failed";
  }
</script>

<header class="settings-about hero">
  <svg class="about-r" viewBox="0 0 124 108" aria-label="R"
    ><path
      fill="currentColor"
      d="M0 0H84C107 0 124 16 124 37C124 56 110 72 88 74L122 108H89L37 55V108H1L15 63Q18 50 32 50H86C103 50 104 24 86 24H22Z"
    /><path class="fold" d="M37 55V108H1L15 63Q18 50 32 50Z" /></svg
  >
  <div class="identity">
    <strong>Rich Browser</strong><span class="platform">{m.folio_publish()} · loveashzxc</span>
    <p class="meta">
      <span class="version">{about ? m.about_version({ version: about.version }) : ""}</span>
    </p>
    <p class="platform">{platform} · {m.folio_engine()} WebView2</p>
    <Button
      size="compact"
      variant="ghost"
      aria-expanded={licensing}
      aria-controls="about-licenses"
      onclick={() => (licensing = !licensing)}>{m.about_licenses()}</Button
    >
  </div>
</header>
{#if licensing}
  <SettingsGroup title={m.about_licenses()}>
    <div class="licenses" id="about-licenses">
      {#each licenses as license (license.name)}
        <SettingsRow title={license.name} description={license.terms}>
          <Button
            size="compact"
            variant="ghost"
            onclick={() => void commands.browserOpenUrl(license.url, true)}
            >{m.about_licenses_full()}</Button
          >
        </SettingsRow>
      {/each}
      <SettingsRow title={m.about_licenses_source()} description={sourceUrl}>
        <Button
          size="compact"
          variant="ghost"
          onclick={() => void commands.browserOpenUrl(sourceUrl, true)}
          >{m.about_licenses_source()}</Button
        >
      </SettingsRow>
    </div>
  </SettingsGroup>
{/if}
<SettingsGroup title={m.about_group_software()}>
  <ReleaseSettings />
  {#if restart}
    <SettingsRow
      title={m.update_restart_title()}
      description={restart === "profile"
        ? m.update_restart_profile_detail()
        : m.update_restart_runtime_detail()}
    >
      <Button
        size="compact"
        variant="primary"
        pending={runtime.pendingRelaunch()}
        onclick={() => void runtime.relaunch()}
        >{restart === "profile" ? m.navigation_error_restart() : m.update_restart_finish()}</Button
      >
    </SettingsRow>
  {/if}
  {#if security}
    <SettingsRow
      title={security === "browser_runtime"
        ? m.update_webview_title()
        : m.update_security_system_title()}
      description={security === "browser_runtime"
        ? m.update_webview_detail()
        : m.update_security_detail()}
    >
      <span></span>
    </SettingsRow>
  {/if}
  <SettingsRow
    settingId="about.diagnostics"
    title={m.pref_about_diagnostics()}
    description={copyOutcome === "failed"
      ? m.about_diagnostics_failed()
      : copyOutcome === "blocked"
        ? m.about_diagnostics_blocked()
        : m.pref_about_diagnostics_help()}
  >
    <div class="actions">
      <Button
        size="compact"
        variant="ghost"
        pending={reading === "review"}
        disabled={reading === "copy"}
        aria-expanded={reviewing}
        aria-controls="about-diagnostics-report"
        onclick={() => void toggleReview()}
        >{reviewing ? m.about_diagnostics_hide() : m.about_diagnostics_review()}</Button
      >
      <Button
        size="compact"
        pending={reading === "copy"}
        disabled={reading === "review"}
        onclick={() => void copyDiagnostics()}>{m.about_diagnostics_copy()}</Button
      >
    </div>
  </SettingsRow>
  {#if reviewing && report !== null}
    <div class="report" id="about-diagnostics-report">
      <textarea readonly rows="12" spellcheck="false" aria-label={m.pref_about_diagnostics()}
        >{report}</textarea
      >
    </div>
  {/if}
  <SettingsRow title={m.about_logs()} description={m.about_logs_help()}>
    <Button size="compact" onclick={() => void commands.diagnosticsShowLogs().catch(() => false)}
      >{m.about_logs_show()}</Button
    >
  </SettingsRow>
</SettingsGroup>
<SettingsGroup title={m.settings_advanced()}>
  <SettingsRow
    settingId="about.reset"
    title={m.pref_about_reset()}
    description={outcome === "done"
      ? m.about_reset_done()
      : outcome === "failed"
        ? m.about_reset_failed()
        : m.pref_about_reset_help()}
  >
    <div class="actions">
      {#if confirming}
        <Button
          size="compact"
          variant="ghost"
          disabled={resetting}
          onclick={() => (confirming = false)}>{m.action_cancel()}</Button
        >
        <Button size="compact" variant="danger" pending={resetting} onclick={() => void reset()}
          >{m.about_reset_confirm()}</Button
        >
      {:else}
        <Button
          size="compact"
          onclick={() => {
            outcome = null;
            confirming = true;
          }}>{m.about_reset_action()}</Button
        >
      {/if}
    </div>
  </SettingsRow>
</SettingsGroup>

<style>
  .hero {
    border-radius: var(--radius-card);
    background: var(--color-fill);
    padding: 26px 16px;
    gap: 12px;
    margin-bottom: 20px;
  }

  .identity {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
  }

  .about-r {
    width: 64px;
    color: var(--color-text);
  }

  .fold {
    fill: var(--color-muted);
  }

  .identity strong {
    font-size: 23px;
    line-height: 1.2;
    letter-spacing: -0.035em;
    font-weight: 600;
  }

  .meta,
  .platform {
    display: flex;
    align-items: center;
    gap: 4px;
    margin: 0;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.4;
  }

  .version {
    color: var(--color-label-secondary);
    font-weight: 500;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
  }

  .report {
    padding: 0 18px 14px;
  }

  .report + :global(.ui-settings-row)::before {
    content: "";
    position: absolute;
    inset-inline: 16px 0;
    top: 0;
    height: 1px;
    background: var(--color-border);
  }

  .report textarea {
    box-sizing: border-box;
    inline-size: 100%;
    margin: 0;
    padding: 12px 14px;
    resize: vertical;
    border: 0;
    border-radius: var(--radius-field);
    background: var(--color-field);
    color: var(--color-text);
    font-family: var(--font-mono);
    font-size: var(--text-label);
    line-height: 1.55;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .report textarea:focus-visible {
    outline: 2px solid var(--color-ring);
    outline-offset: 2px;
  }
</style>
