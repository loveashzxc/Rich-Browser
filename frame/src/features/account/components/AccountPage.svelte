<!-- The first section of the settings: the Rich account. -->
<script lang="ts">
  import { onMount, type Component, type ComponentProps } from "svelte";
  import { account } from "$domain/account";
  import { commands, type AccountKeep, type AccountTrouble } from "$shared/ipc/bindings";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import SettingsGroup from "$shared/ui/SettingsGroup";
  import SettingsRow from "$shared/ui/SettingsRow";
  import Switch from "$shared/ui/Switch";
  import {
    Alert02Icon,
    Bookmark02Icon,
    Clock01Icon,
    Key01Icon,
    Layers01Icon,
    Note01Icon,
    PaintBoardIcon,
    PuzzleIcon,
    Tick02Icon,
    WifiDisconnected01Icon,
  } from "@hugeicons/core-free-icons";
  import { size, when } from "../lib/format";
  import { say } from "../lib/troubles";
  import type Dialogs from "./AccountDialogs.svelte";
  import type { Question } from "./AccountDialogs.svelte";

  let question = $state<Question>(null);
  let changed = $state(false);
  let failure = $state("");

  onMount(() => {
    void account.watch();
  });

  const view = $derived(account.current());

  // The dialogs and their controls come when one is first wanted.
  let AccountDialogs = $state.raw<Component<
    ComponentProps<typeof Dialogs>,
    Record<string, never>,
    "question"
  > | null>(null);
  $effect(() => {
    if (AccountDialogs || (!question && (view?.step.kind ?? "idle") === "idle")) return;
    void import("./AccountDialogs.svelte").then((module) => (AccountDialogs = module.default));
  });
  const last = $derived(view?.last_taken ? when(view.last_taken) : "");

  const rows: [keyof AccountKeep, () => string, (() => string)?, typeof Key01Icon?][] = [
    ["passwords", m.account_keep_passwords, undefined, Key01Icon],
    ["tabs", m.account_keep_tabs, undefined, Layers01Icon],
    ["bookmarks", m.account_keep_bookmarks, undefined, Bookmark02Icon],
    ["settings", m.account_keep_settings, undefined, PaintBoardIcon],
    ["notes", m.account_keep_notes, undefined, Note01Icon],
    ["extensions", m.account_keep_extensions, m.account_keep_extensions_help, PuzzleIcon],
    ["history", m.account_keep_history, m.account_keep_history_help],
  ];

  const google = () => void account.signIn({ external: false, back: true });
  const save = () => void account.call({ kind: "save" });

  async function act(action: Parameters<typeof account.call>[0]) {
    failure = "";
    changed = false;
    const trouble = account.troubleOf(await account.call(action));
    if (trouble) failure = say(trouble);
  }

  const warning = $derived.by(() => {
    if (view?.restart_held)
      return {
        icon: Alert02Icon,
        title: m.account_restart_needed(),
        text: m.account_restart_held(),
        action: m.account_restart(),
        run: () => void commands.appRelaunch(),
      };
    const trouble: AccountTrouble | null = view?.trouble ?? null;
    if (!trouble) return null;
    if (trouble === "offline")
      return {
        icon: WifiDisconnected01Icon,
        title: m.account_offline_title(),
        text: last ? m.account_offline_text({ time: last }) : m.account_retry_online(),
        action: m.account_try_now(),
        run: save,
      };
    if (trouble === "signed_out" || trouble === "no_access" || trouble === "key_gone")
      return {
        icon: Alert02Icon,
        title: m.account_off_title(),
        text: trouble === "key_gone" ? m.account_key_gone() : m.account_off_text(),
        action: m.account_sign_in_again(),
        run: google,
      };
    return {
      icon: Alert02Icon,
      title: trouble === "full" ? m.account_full_title() : m.account_other_title(),
      text:
        trouble === "full"
          ? last
            ? m.account_full_text({ time: last })
            : m.account_full_text_first()
          : ["too_large", "unreadable", "passwords"].includes(trouble)
            ? say(trouble)
            : m.account_other_text(),
      action: m.account_try_again(),
      run: save,
    };
  });
</script>

{#if view && !view.on}
  <p class="lead">{m.account_lead()}</p>
  <SettingsGroup title={m.account_name()}>
    <div class="offer">
      {#if view.available}
        <p>{m.account_offer()}</p>
        <ul>
          {#each rows.slice(0, 6) as [key, label, , icon] (key)}
            <li>
              {#if icon}<Icon {icon} size={15} />{/if}{label()}
            </li>
          {/each}
        </ul>
        <div class="go">
          <Button variant="primary" onclick={google}>{m.account_sign_in()}</Button>
          <span>{m.account_free()}</span>
        </div>
      {:else}
        <p role="status"><b>{m.account_unavailable()}</b></p>
        <p>{m.account_unavailable_help()}</p>
      {/if}
    </div>
  </SettingsGroup>
  <SettingsGroup title={m.account_who()}>
    <SettingsRow title={m.account_who_you()} description={m.account_who_you_help()}
      ><span></span></SettingsRow
    >
    <SettingsRow title={m.account_who_drive()} description={m.account_who_drive_help()}
      ><span></span></SettingsRow
    >
  </SettingsGroup>
{:else if view}
  <p class="lead">{view.email}</p>
  {#if warning}
    <div class="warning" role="alert">
      <Icon icon={warning.icon} size={22} />
      <span><b>{warning.title}</b>{warning.text}</span>
      <Button variant="primary" onclick={warning.run}>{warning.action}</Button>
    </div>
  {/if}
  <SettingsGroup title={m.account_copy()}>
    <div class="state" role="status">
      <span class="disc" data-state={warning || !view.last_taken ? "waiting" : "saved"}>
        <Icon icon={warning || !view.last_taken ? Clock01Icon : Tick02Icon} size={20} />
      </span>
      <span class="words">
        {#if view.saving}<b>{m.account_saving()}</b>
        {:else if view.trouble && last}<b>{m.account_stale({ time: last })}</b>
          <small>{m.account_stale_detail()}</small>
        {:else if view.last_taken}<b>{m.account_saved()}</b>
          <small>{m.account_saved_detail({ time: last, size: size(view.last_size) })}</small>
        {:else}<b>{m.account_not_yet()}</b>
          <small>{m.account_not_yet_detail()}</small>{/if}
      </span>
      {#if !warning}<Button pending={view.saving} onclick={save}>{m.account_save_now()}</Button
        >{/if}
    </div>
    <SettingsRow title={m.account_from_copy()} description={m.account_from_copy_help()}>
      <Button onclick={() => (question = "pick")}>{m.account_choose()}</Button>
    </SettingsRow>
  </SettingsGroup>

  {#if view.offered.length}
    <SettingsGroup
      title={m.account_ready_extensions({ count: view.offered.length })}
      description={m.account_ready_extensions_help()}
    >
      {#each view.offered as extension (extension.id)}
        <SettingsRow title={extension.name}>
          <Button
            onclick={() =>
              void commands.browserOpenUrl(
                `https://chromewebstore.google.com/detail/${encodeURIComponent(extension.id)}`,
                true,
              )}>{m.account_open_store()}</Button
          >
        </SettingsRow>
      {/each}
      <SettingsRow title={m.account_forget_list()}>
        <Button variant="ghost" onclick={() => void act({ kind: "forget_extensions" })}>
          {m.account_forget()}
        </Button>
      </SettingsRow>
    </SettingsGroup>
  {/if}

  <SettingsGroup title={m.account_what()} description={m.account_no_logins()}>
    {#each rows as [key, label, help] (key)}
      <SettingsRow title={label()} description={help?.()}>
        <Switch
          label={label()}
          labelHidden
          checked={view.keep[key]}
          onchange={(value) => void act({ kind: "keep", keep: { ...view.keep, [key]: value } })}
        />
      </SettingsRow>
    {/each}
  </SettingsGroup>
  {#if failure}<p class="failure" role="alert">{failure}</p>{/if}

  <SettingsGroup title={m.account_protection()}>
    <SettingsRow title={m.account_password()} description={m.account_password_help()}>
      {#if changed}<span class="done" role="status">{m.account_password_changed()}</span>{/if}
      <Button onclick={() => ((changed = false), (question = "password"))}>
        {m.account_change()}
      </Button>
    </SettingsRow>
    <SettingsRow title={m.account_code()} description={m.account_code_help()}>
      <Button onclick={() => void act({ kind: "new_code" })}>{m.account_new_code()}</Button>
    </SettingsRow>
  </SettingsGroup>

  <SettingsGroup title={m.account_exit()}>
    <SettingsRow title={m.account_sign_out_here()} description={m.account_sign_out_here_help()}>
      <Button onclick={() => (question = "out")}>{m.account_sign_out()}</Button>
    </SettingsRow>
    <SettingsRow title={m.account_delete_all()} description={m.account_delete_all_help()}>
      <Button variant="danger" onclick={() => (question = "wipe")}>{m.account_delete()}</Button>
    </SettingsRow>
  </SettingsGroup>
{/if}

{#if view && AccountDialogs}
  <AccountDialogs {view} bind:question onchanged={() => (changed = true)} />
{/if}

<style>
  .lead {
    margin: 0 0 24px;
    color: var(--color-muted);
    font-size: var(--text-label);
    line-height: 1.5;
  }

  .offer {
    padding: 18px;
  }

  .offer p {
    max-width: 52ch;
    margin: 0 0 14px;
    font-size: var(--text-body);
    line-height: 1.55;
  }

  .offer ul {
    display: grid;

    /* Two columns as drawn, one where the window is narrow. */
    grid-template-columns: repeat(auto-fit, minmax(max(220px, 40%), 1fr));
    gap: 8px 16px;
    margin: 0 0 18px;
    padding: 0;
    list-style: none;
    font-size: var(--text-label);
  }

  .offer li {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .offer li :global(svg) {
    color: var(--color-accent);
  }

  .go {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
  }

  .go span,
  .done {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .warning {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
    margin-block-end: 24px;
    padding: 14px 18px;
    border: 1px solid color-mix(in srgb, var(--color-warning) 45%, transparent);
    border-radius: var(--radius-card);
    background: color-mix(in srgb, var(--color-warning) 14%, var(--color-surface));
    font-size: var(--text-label);
    line-height: 1.5;
  }

  .warning > span {
    display: grid;
    flex: 1;
    min-width: 200px;
  }

  .state {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
    padding: 14px 18px;
    border-bottom: 1px solid var(--color-border);
  }

  .disc {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: var(--radius-control);
    color: var(--color-success);
    background: color-mix(in srgb, currentcolor 18%, transparent);
  }

  .disc[data-state="waiting"] {
    color: var(--color-warning);
  }

  .words {
    display: grid;
    flex: 1;
    gap: 2px;
    min-width: 180px;
  }

  .words b {
    font-size: var(--text-page-title);
    font-weight: 550;
  }

  .words small {
    color: var(--color-muted);
    font-size: var(--text-label);
  }

  .failure {
    margin: -18px 16px 24px;
    color: var(--color-danger);
    font-size: var(--text-label);
  }
</style>
