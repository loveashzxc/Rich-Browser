<script lang="ts">
  import { ArrowRight01Icon, Tick02Icon } from "@hugeicons/core-free-icons";
  import { onMount, tick, untrack } from "svelte";
  import { pagePasswords } from "$domain/page-passwords";
  import * as tabLayout from "$session/tab-layout.svelte";
  import * as m from "$shared/i18n/messages";
  import type { PagePasswordReply } from "$shared/ipc/bindings";
  import Button from "$shared/ui/Button";
  import Icon from "$shared/ui/Icon";
  import { refusal } from "../lib/refusal";
  import { siteName } from "../lib/site";
  import PasswordAccountPicker from "./PasswordAccountPicker.svelte";
  import PasswordCard from "./PasswordCard.svelte";
  import PasswordSaveReview from "./PasswordSaveReview.svelte";

  let {
    tab,
    kind,
    profile,
    onclose,
    onmanage,
  }: {
    tab: string;
    kind: "offer" | "fill";
    /** The profile's name, for where a login is kept. */
    profile: string;
    onclose: () => void;
    onmanage: () => void;
  } = $props();

  type Reply = PagePasswordReply | null;
  type View =
    | { kind: "loading" }
    | Extract<PagePasswordReply, { kind: "offer" | "accounts" }>
    | { kind: "done"; title: string; username: string }
    | { kind: "said"; text: string };

  const SAVED_MS = 4000;
  const FILLED_MS = 2500;
  let view = $state.raw<View>({ kind: "loading" });
  let root = $state<HTMLDivElement>();
  /** Windows Hello takes the focus and gives it back late. From the choice on,
      losing it is not the person leaving, and must not hide the answer. */
  let chosen = false;
  let saving = false;
  let alive = true;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const found = $derived.by(() => {
    if (view.kind !== "accounts") return [];
    const { origin, accounts } = view;
    return accounts.map((account, at) => ({ ...account, id: String(at), origin }));
  });
  const heading = $derived(kind === "fill" ? m.page_password_fill() : m.menu_passwords());

  function say(reply: Reply) {
    view = {
      kind: "said",
      text:
        reply?.kind === "refused"
          ? refusal(reply.reason)
          : reply?.kind === "no_accounts"
            ? m.page_password_no_accounts({ site: siteName(reply.origin) })
            : m.page_password_no_form(),
    };
  }

  async function open() {
    const reply = await pagePasswords.request(tab, { kind: kind === "fill" ? "find" : "offer" });
    if (!alive) {
      if (reply?.kind === "accounts")
        void pagePasswords.request(tab, { kind: "cancel", id: reply.id });
      return;
    }
    if (kind === "offer" && saving) return;
    if (reply?.kind === "accounts" || reply?.kind === "offer") view = reply;
    else if (kind === "offer") onclose();
    else say(reply);
    // Only what the person asked for takes the keyboard from the page.
    if (kind !== "fill") return;
    await tick();
    root?.querySelector<HTMLElement>(".account, .manage, [role=dialog]")?.focus();
  }

  async function save(account: string | null) {
    if (view.kind !== "offer") return;
    const { id, update, accounts } = view;
    const at = Number(account ?? 0);
    saving = true;
    // Native lets the offer go as it saves; the answer still has to be read.
    pagePasswords.answer(tab);
    const reply = await pagePasswords.request(tab, { kind: "save", id, account: at });
    if (!alive) return;
    if (reply?.kind !== "done") {
      say(reply ?? { kind: "refused", reason: "unavailable" });
      return;
    }
    const title = update ? m.page_password_updated() : m.page_password_saved();
    view = { kind: "done", title, username: accounts[at] ?? "" };
    timer = setTimeout(onclose, SAVED_MS);
  }

  async function fill(account: string) {
    if (view.kind !== "accounts") return;
    const { id, accounts } = view;
    chosen = true;
    const reply = await pagePasswords.request(tab, { kind: "fill", id, account: Number(account) });
    if (!alive) return;
    if (reply?.kind !== "done") {
      say(reply ?? { kind: "refused", reason: "unavailable" });
      return;
    }
    // The fields may have held the same login already: the page alone would
    // look as if nothing happened.
    const username = accounts[Number(account)]?.username ?? "";
    view = { kind: "done", title: m.page_password_filled(), username };
    timer = setTimeout(onclose, FILLED_MS);
  }

  function dismiss() {
    if (view.kind === "offer") void pagePasswords.request(tab, { kind: "dismiss", id: view.id });
    onclose();
  }

  // Another sign-in in this tab replaces the offer that was on screen.
  $effect(() => {
    void pagePasswords.heard(tab);
    if (kind === "offer") untrack(() => ["loading", "offer"].includes(view.kind) && void open());
  });

  onMount(() => {
    if (kind === "fill") void open();
    return () => {
      alive = false;
      clearTimeout(timer);
      // Coming back to the tab does not ask again on its own.
      if (kind === "fill") pagePasswords.close(tab);
      if (view.kind === "accounts")
        void pagePasswords.request(tab, { kind: "cancel", id: view.id });
    };
  });

  // The card stands over the page, where native has to cut the chrome for it.
  const owner = {};
  $effect(() => {
    if (root) tabLayout.showRequestPanel(owner, root, kind === "fill" ? onclose : undefined);
    return () => tabLayout.hidePanel(owner);
  });
</script>

<!-- A press on the page takes the window's focus with it. -->
<svelte:window
  onblur={() => {
    if (kind === "fill" && !chosen) onclose();
  }}
/>

<div bind:this={root}>
  {#if view.kind === "offer"}
    {@const { origin, accounts, update, id } = view}
    <PasswordSaveReview
      review={update
        ? {
            kind: "update",
            ticket: String(id),
            origin,
            accounts: accounts.map((username, at) => ({ id: String(at), username })),
          }
        : { kind: "save", ticket: String(id), origin, username: accounts[0] ?? "" }}
      labels={{
        saveTitle: m.page_password_save_title(),
        updateTitle: m.page_password_update_title(),
        save: m.search_save(),
        update: m.page_password_update(),
        cancel: m.action_cancel(),
        close: m.panel_close(),
        account: m.page_password_choose(),
        username: m.page_request_sign_in_username(),
        password: m.page_request_sign_in_password(),
        replacement: m.vault_new(),
        local: m.page_password_local({ profile }),
      }}
      onconfirm={(_, account) => void save(account)}
      oncancel={dismiss}
    />
  {:else if view.kind === "done"}
    <PasswordCard label={view.title} heading="Rich Browser" close={m.panel_close()} {onclose}>
      <div class="saved" role="status">
        <span class="tick" aria-hidden="true"><Icon icon={Tick02Icon} size={24} /></span>
        <h2>{view.title}</h2>
        <p>{view.username}</p>
      </div>
      <Button onclick={onmanage}
        >{m.page_password_manage()} <Icon icon={ArrowRight01Icon} size={14} /></Button
      >
    </PasswordCard>
  {:else if kind === "fill"}
    <PasswordAccountPicker
      origin={view.kind === "accounts" ? view.origin : null}
      status={view.kind === "accounts"
        ? "ready"
        : view.kind === "loading"
          ? "loading"
          : "unavailable"}
      accounts={found}
      labels={{
        title: heading,
        close: m.panel_close(),
        empty: "",
        loading: m.surface_loading(),
        unavailable: view.kind === "said" ? view.text : "",
        manage: m.page_password_manage(),
      }}
      onchoose={(account) => void fill(account)}
      {onclose}
      {onmanage}
    />
  {:else if view.kind === "said"}
    <PasswordCard label={heading} heading="Rich Browser" close={m.panel_close()} {onclose}>
      <p role="alert">{view.text}</p>
    </PasswordCard>
  {/if}
</div>

<style>
  h2,
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .saved {
    display: grid;
    justify-items: center;
    gap: 4px;
    padding-block: 6px;
    text-align: center;
  }

  .saved h2 {
    font-size: var(--text-title);
    font-weight: 650;
    line-height: 1.3;
  }

  .saved p {
    color: var(--color-muted);
  }

  .tick {
    display: grid;
    place-items: center;
    inline-size: 48px;
    block-size: 48px;
    margin-block-end: 6px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--color-success) 16%, transparent);
    color: var(--color-success);
    animation: settle var(--motion-page) var(--ease-emphasized) backwards;
  }

  @keyframes settle {
    from {
      opacity: 0;
      transform: scale(0.7);
    }
  }
</style>
