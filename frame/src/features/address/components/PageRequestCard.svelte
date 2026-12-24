<script lang="ts">
  import {
    Alert02Icon,
    Download01Icon,
    Image01Icon,
    LinkSquare02Icon,
    LockIcon,
  } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import type {
    OperationAdmission,
    PageRequestAnswer,
    PageRequestView,
  } from "$shared/ipc/bindings";
  import { commands } from "$shared/ipc/bindings";
  import { settle } from "$domain/operations";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { untrack } from "svelte";
  import Icon from "$shared/ui/Icon";
  import Button from "$shared/ui/Button";
  import Field from "$shared/ui/Field";

  let { tab, serial, request }: { tab: string; serial: number; request: PageRequestView } =
    $props();
  let always = $state(false);
  let answering = $state(false);
  let failed = $state(false);
  let username = $state("");
  let password = $state("");
  let fields = $state<HTMLDivElement>();

  // Signing in: the site, or the proxy in front of it, asks for a username
  // and password. Only the host is shown; the server's own text never is.
  let auth = $derived(request.kind === "http_auth" ? request : null);
  $effect(() => {
    if (auth) fields?.querySelector("input")?.focus();
  });

  function signIn() {
    if (!auth || !username || answering) return;
    const credentials = { username, password };
    username = "";
    password = "";
    void applyAnswer(commands.tabsAnswerSignIn(tab, auth.request, credentials));
  }

  function cancelSignIn() {
    if (!auth || answering) return;
    password = "";
    void applyAnswer(commands.tabsAnswerSignIn(tab, auth.request, null));
  }

  // The card sits inside the address form, so Enter must not submit that.
  function signInKey(event: KeyboardEvent) {
    if (event.isComposing) return;
    if (event.key === "Enter") {
      event.preventDefault();
      event.stopPropagation();
      signIn();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancelSignIn();
    }
  }

  // A link for another app, and a new tab the page could not open, wait here
  // under the field, in chrome the page cannot draw over, until answered.
  let app = $derived(request.kind === "external_app" ? request : null);
  // A hung page: the person may wait for it or reload it in a fresh view.
  let hung = $derived(request.kind === "unresponsive");
  let picture = $derived(request.kind === "image_text" ? request : null);
  let copied = $state(false);
  async function copyText() {
    if (!picture?.text) return;
    try {
      await navigator.clipboard.writeText(picture.text);
      copied = true;
    } catch {
      failed = true;
    }
  }
  // The text is the person's own request, not a question: Esc and a press
  // anywhere else put it away, on the page as in the chrome.
  let card = $state<HTMLDivElement>();
  $effect(() => {
    if (!picture) return;
    card?.focus({ preventScroll: true });
    const press = (event: PointerEvent) => {
      if (event.target instanceof Node && !card?.contains(event.target))
        untrack(() => void answer("dismiss"));
    };
    window.addEventListener("pointerdown", press, true);
    return () => window.removeEventListener("pointerdown", press, true);
  });
  let seenCommand = untrack(() => ui.uiCommand().seq);
  $effect(() => {
    const command = ui.uiCommand();
    if (command.seq === seenCommand) return;
    seenCommand = command.seq;
    if (command.id === "tab.selection.pageClick")
      untrack(() => {
        if (picture) void answer("dismiss");
      });
  });
  let navigationRefused = $derived(request.kind === "navigation_refused" ? request : null);
  // A site that wants to save a file: asked once per site, or for a download
  // nobody clicked even where the site is allowed.
  let download = $derived(request.kind === "download" ? request : null);
  // AutoFill on a page that is not encrypted: a password filled there
  // crosses the network readable.
  let fill = $derived(request.kind === "insecure_autofill" ? request : null);
  let title = $derived(
    picture
      ? picture.text
        ? m.image_text_title()
        : picture.language !== null
          ? m.image_text_no_language({ language: picture.language })
          : picture.unreadable
            ? m.image_text_unreadable()
            : m.image_text_empty()
      : download
        ? download.allowed
          ? m.page_request_download_unclicked_title({ site: download.site })
          : m.page_request_download_title({ site: download.site })
        : fill
          ? m.page_request_autofill_insecure_title()
          : auth
            ? auth.proxy
              ? m.page_request_sign_in_proxy_title({ host: auth.host })
              : m.page_request_sign_in_title({ host: auth.host })
            : app
              ? app.app
                ? m.page_request_app_title({ app: app.app })
                : m.page_request_app_missing({ scheme: app.scheme })
              : hung
                ? m.page_request_unresponsive_title()
                : navigationRefused
                  ? navigationRefused.embedded
                    ? m.page_request_embedded_refused_title()
                    : m.page_request_navigation_refused_title()
                  : m.page_request_popup_title(),
  );
  let detail = $derived(
    picture
      ? picture.language !== null
        ? m.image_text_add_language()
        : null
      : download
        ? download.filename
        : fill
          ? m.page_request_autofill_insecure_detail({ host: fill.host })
          : app
            ? app.app
              ? app.site
                ? m.page_request_app_detail({ site: app.site })
                : m.page_request_app_detail_page()
              : null
            : hung
              ? m.page_request_unresponsive_detail()
              : navigationRefused
                ? navigationRefused.embedded
                  ? m.page_request_embedded_refused_detail()
                  : m.page_request_navigation_refused_detail()
                : request.kind === "popup" && request.host
                  ? request.host
                  : null,
  );
  let openable = $derived(
    app ? app.app !== null : request.kind === "popup" && request.host !== null,
  );
  // The site asking, when its profile can keep allowing its pop-ups.
  let popupSite = $derived(request.kind === "popup" ? request.site : null);

  // The answer names the request shown, so it never lands on a newer one.
  function answer(value: PageRequestAnswer) {
    if (answering) return;
    return applyAnswer(commands.tabsAnswerPageRequest(tab, serial, value));
  }

  async function applyAnswer(admission: Promise<OperationAdmission>) {
    answering = true;
    failed = false;
    const result = await settle(admission);
    answering = false;
    failed = result.outcome === "failed" || result.outcome === "rejected";
  }
</script>

<div
  bind:this={card}
  class="page-request"
  class:download={!!download}
  class:picture={!!picture}
  onkeydown={(event) => {
    if ((download || picture) && event.key === "Escape" && !event.isComposing) {
      event.stopPropagation();
      event.preventDefault();
      void answer("dismiss");
    }
  }}
  role="alertdialog"
  tabindex="-1"
  aria-label={title}
  data-zephium-page-request
>
  <div class="head">
    <Icon
      icon={picture
        ? Image01Icon
        : auth
          ? LockIcon
          : app
            ? LinkSquare02Icon
            : download
              ? Download01Icon
              : Alert02Icon}
      size={download || picture ? 18 : 14}
    />
    <div class="words">
      <p class="title">{title}</p>
      {#if detail}<p class="detail">{detail}</p>{/if}
    </div>
  </div>
  {#if picture}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    {#if picture.text}
      <!-- Plain text: the picture's words are the page's, never markup. -->
      <pre class="read">{picture.text}</pre>
    {/if}
    <div class="actions">
      <Button size="compact" variant="ghost" onclick={() => answer("dismiss")}>
        {m.image_text_close()}
      </Button>
      {#if picture.text}
        <Button size="compact" variant="primary" onclick={copyText}>
          {copied ? m.image_text_copied() : m.image_text_copy()}
        </Button>
      {/if}
    </div>
  {:else if auth}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {:else if auth.retry}
      <p class="notice" role="alert">{m.page_request_sign_in_retry()}</p>
    {/if}
    {#if auth.insecure}
      <p class="notice">{m.page_request_sign_in_insecure()}</p>
    {/if}
    <div class="fields" bind:this={fields}>
      <Field
        label={m.page_request_sign_in_username()}
        bind:value={username}
        autocomplete="off"
        autocapitalize="off"
        spellcheck={false}
        onkeydown={signInKey}
      />
      <Field
        label={m.page_request_sign_in_password()}
        type="password"
        bind:value={password}
        autocomplete="off"
        onkeydown={signInKey}
      />
    </div>
    <div class="actions">
      <Button size="compact" variant="ghost" disabled={answering} onclick={cancelSignIn}>
        {m.page_request_cancel()}
      </Button>
      <Button size="compact" variant="primary" disabled={answering || !username} onclick={signIn}>
        {m.page_request_sign_in_submit()}
      </Button>
    </div>
  {:else if download}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    {#if download.unclicked}
      <p class="notice">{m.page_request_download_unclicked()}</p>
    {/if}
    <div class="actions">
      <Button size="compact" variant="ghost" onclick={() => answer("dismiss")}>
        {download.allowed ? m.page_request_cancel() : m.page_request_not_now()}
      </Button>
      <Button size="compact" variant="primary" onclick={() => answer("allow")}>
        {download.allowed ? m.page_request_download_once() : m.page_request_download_allow()}
      </Button>
    </div>
  {:else if fill}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    <div class="actions">
      <Button size="compact" variant="ghost" onclick={() => answer("dismiss")}>
        {m.page_request_cancel()}
      </Button>
      <Button size="compact" variant="primary" onclick={() => answer("allow")}>
        {m.page_request_autofill_insecure_fill()}
      </Button>
    </div>
  {:else if hung}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    <div class="actions">
      <Button size="compact" variant="ghost" onclick={() => answer("dismiss")}>
        {m.page_request_wait()}
      </Button>
      <Button size="compact" variant="primary" onclick={() => answer("allow")}>
        {m.navigation_error_reload()}
      </Button>
    </div>
  {:else}
    {#if failed}
      <p class="notice" role="alert">{m.page_request_failed()}</p>
    {/if}
    {#if app?.app && app.site}
      <label class="always">
        <input type="checkbox" bind:checked={always} />
        {m.page_request_app_always({ site: app.site })}
      </label>
    {:else if popupSite}
      <label class="always">
        <input type="checkbox" bind:checked={always} />
        {m.page_request_popup_always({ site: popupSite })}
      </label>
    {/if}
    <div class="actions">
      <Button
        size="compact"
        variant="ghost"
        onclick={() => answer(popupSite && always && !openable ? "always_allow" : "dismiss")}
      >
        {openable ? m.page_request_cancel() : m.page_request_dismiss()}
      </Button>
      {#if openable}
        <Button
          size="compact"
          variant="primary"
          onclick={() => answer((app || popupSite) && always ? "always_allow" : "allow")}
        >
          {m.page_request_open()}
        </Button>
      {/if}
    </div>
  {/if}
</div>

<style>
  .page-request {
    display: grid;
    gap: 12px;
    max-height: calc(100dvh - 120px);
    overflow-y: auto;
    padding: 14px;
    border-radius: var(--radius-aside);
    background: var(--color-float);
    box-shadow: var(--shadow-float);
    color: var(--color-text);
  }

  .page-request:focus {
    outline: none;
  }

  .page-request.download {
    padding: calc(8px + var(--g));
    gap: 14px;
    background: color-mix(in srgb, var(--color-raised) var(--wash-raised), transparent);
    backdrop-filter: blur(26px) saturate(127%);
  }

  .download .head > :global(svg) {
    color: var(--color-accent-text);
  }

  .title {
    margin: 0;
    font-size: 12px;
    font-weight: 500;
    line-height: 16px;
    overflow-wrap: anywhere;
  }

  .detail {
    margin: 0;
    color: var(--color-muted);
    font-size: 11px;
    line-height: 14px;
    overflow-wrap: anywhere;
  }

  .picture .title,
  .read {
    font-size: 14px;
    line-height: 20px;
  }

  .read {
    max-height: min(320px, 45dvh);
    margin: 0;
    overflow: auto;
    font-family: inherit;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    cursor: text;
  }

  .actions {
    display: flex;
    gap: 6px;
    justify-content: flex-end;
  }

  .download .title {
    font-size: 14px;
    line-height: 20px;
    font-weight: 600;
  }

  .download .detail {
    margin-top: 6px;
    font-size: 13px;
    line-height: 18px;
    unicode-bidi: plaintext;
  }

  .download .actions {
    flex-wrap: wrap;
  }

  .head {
    display: flex;
    gap: 8px;
    align-items: flex-start;
  }

  .head > :global(svg) {
    flex: none;
    margin-block-start: 2px;
    color: var(--color-muted);
  }

  .words {
    min-inline-size: 0;
  }

  .notice {
    margin: 0;
    color: var(--color-danger);
    font-size: 11px;
    line-height: 14px;
  }

  .fields {
    display: grid;
    gap: 6px;
  }

  .always {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--color-muted);
    font-size: 11px;
    line-height: 14px;
  }
</style>
