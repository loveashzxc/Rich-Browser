<script lang="ts">
  import { folio } from "$domain/appearance";
  import { installCloseService } from "$shared/lib/close";
  import "$styles/global.css";
  import { updateNotices } from "$features/updates";
  import { loadMenus } from "$features/menus";
  import { handleNativeSection } from "$features/settings";
  import { onMount, untrack, type Component } from "svelte";
  import {
    WebExtensionAccessPrompt,
    WebExtensionFailure,
    WebExtensionReview,
  } from "$features/webext";
  import { webext } from "$domain/webext";
  import { PagePermissionPrompt } from "$features/permissions";
  import * as sidebar from "$session/sidebar-mode.svelte";
  import * as tabLayout from "$session/tab-layout.svelte";
  import { Dividers } from "$features/split";
  import { commands } from "$shared/ipc/bindings";
  import { blocker } from "$domain/blocker";
  import { extensions } from "$domain/extensions";
  import { favicons } from "$domain/favicons";
  import { layout } from "$domain/layout";
  import { operations } from "$domain/operations";
  import { pagePermissions } from "$domain/permissions";
  import { runtime } from "$domain/runtime";
  import { mediaPlayer } from "$domain/media-player";
  import { pagePasswords } from "$domain/page-passwords";
  import { focus } from "$domain/time";
  import { tabs } from "$domain/tabs";
  import { theme } from "$domain/appearance";
  import { uiCommands as ui } from "$domain/ui-commands";
  import { surface as browserPage } from "$domain/surface";
  import * as motion from "$session/motion.svelte";
  import * as tools from "$session/tools.svelte";
  import { preferences } from "$domain/preferences";
  import { keymap } from "$domain/keymap";
  import { browserImport, nativeImportAdapter } from "$domain/browser-import";
  import { findInPage } from "$features/address";
  import { acceleratorFrom } from "$shared/lib/accelerator";
  import { applyLanguage } from "$shared/lib/locale.svelte";
  import { applySpaceTheme, spaceThemeValues } from "$features/tabs";
  import * as m from "$shared/i18n/messages";
  import Shell from "./Shell.svelte";

  // Fetched the first time a link is looked at, not at startup.
  let QuickPreview = $state.raw<typeof import("$features/preview").QuickPreview | null>(null);
  $effect(() => {
    if (layout.preview() && QuickPreview === null)
      void import("$features/preview").then(
        (module) => (QuickPreview = module.QuickPreview),
        () => {},
      );
  });

  // Follows the stored preference and nothing else. Adopting reads the
  // sidebar's own shape; tracked, that read made every toggle re-adopt the
  // not-yet-saved old value, bouncing the column back and forth and cutting
  // the page's slide short.
  $effect(() => {
    const mode = preferences.value("sidebar.mode");
    if (mode === "default" || mode === "compact" || mode === "hidden")
      untrack(() => sidebar.adoptMode(mode));
  });

  // The tab layout is carried to native geometry the same way, as a restored
  // shape at startup and as a deliberate switch afterwards.
  $effect(() => {
    void preferences.value("ui.tab-layout");
    untrack(() => tabLayout.adopt());
  });

  $effect(() => {
    theme.applyUiPreferences(
      preferences.value("ui.accent"),
      preferences.value("ui.reduce-motion") === "true",
    );
  });

  // A space with a theme of its own dresses the whole window while it is
  // active. Read as plain values, so a projection that changes nothing about
  // it does not apply the theme again.
  const worn = $derived(
    spaceThemeValues(tabs.activeSpace()?.theme ?? null, {
      theme: preferences.value("ui.theme"),
      custom: preferences.value("ui.theme-custom"),
    }),
  );
  const wornTheme = $derived(worn.theme);
  const wornCustom = $derived(worn.custom);
  $effect(() => {
    const next = {
      theme: wornTheme,
      custom: wornCustom,
      accent: preferences.value("ui.folio-accent"),
      level: preferences.value("ui.theme-contrast"),
      contrast: preferences.value("ui.contrast") === "true",
      font: preferences.value("ui.font"),
      fontSize: preferences.value("ui.font-size"),
      codeFont: preferences.value("ui.code-font"),
    };
    const space = tabs.activeSpaceId();
    untrack(() =>
      applySpaceTheme(space, JSON.stringify(next), () => theme.applyCustomization(next)),
    );
  });

  $effect(() => void applyLanguage(preferences.value("ui.language")));

  $effect(() => {
    const root = document.documentElement;
    const c = folio.current(preferences.value("ui.folio-colors"));
    root.style.setProperty("--folio-wash", folio.wash(c));
    if (c.colors.length && c.strength) {
      root.style.setProperty("--folio-tint", c.colors[0]!);
      root.style.setProperty("--folio-share", String(c.strength / 8) + "%");
    } else {
      root.style.removeProperty("--folio-tint");
      root.style.removeProperty("--folio-share");
    }
    root.style.setProperty("--folio-amount", String(c.strength / 100));
    root.dataset.address = preferences.value("ui.address-layout");
    theme.applyLayout({
      density: preferences.value("ui.density"),
      contrast: preferences.value("ui.contrast") === "true",
    });
  });

  // A prompt in the sidebar leaves the page and chrome usable; only the
  // sheet, shown without that column, holds the window.
  let pagePermissionSheet = $derived(
    pagePermissions.prompt()?.in_sidebar === false ? pagePermissions.prompt() : null,
  );
  let consentActive = $derived(
    pagePermissionSheet !== null || webext.review() !== null || webext.accessRequest() !== null,
  );

  // Page keystrokes are matched natively (menu bar, engine key tables, the
  // GTK window handler); these are the same keys while chrome has focus,
  // read from the one resolved keymap.
  function handleKeydown(event: KeyboardEvent) {
    // The native content stage is suppressed while this browser-owned modal
    // is active. Keep chrome shortcuts from mutating tabs behind it as well.
    if (consentActive || event.defaultPrevented || event.isComposing) return;
    const pressed = acceleratorFrom(event, false);
    if (pressed === null) return;
    const command = keymap.commandFor(event, false, pressed);
    if (command === null) return;
    event.preventDefault();
    void commands.runCommand(command);
  }

  onMount(installCloseService);
  // The startup read can land before the session has a profile, which lists
  // nothing; read again once the profile is known, and when it changes.
  let extensionProfile = $derived(tabs.profile()?.id);
  $effect(() => {
    if (extensionProfile) void webext.refresh();
  });
  // The listing in front shows the browser's own install button in the page.
  let frontTab = $derived(tabs.activeTab()?.id);
  let frontListing = $derived(
    webext.isAvailable() && browserPage.currentPage() === null
      ? extensions.chromeStoreListingId(tabs.activeTab()?.url ?? "")
      : null,
  );
  // Again as loading ends: a view replaced under the tab starts with none.
  let frontLoading = $derived(tabs.activeTab()?.loading ?? false);
  $effect(() => {
    void frontLoading;
    if (frontTab === undefined || frontListing === null) return;
    webext.showStoreButton(frontTab, frontListing, (state) =>
      state === "remove"
        ? m.webext_store_remove()
        : state === "adding"
          ? m.webext_store_adding()
          : m.webext_store_install(),
    );
  });
  // Drawn in place of the engine's and the system's menus once its code is
  // here; until then, and if it never comes, native opens those.
  let Menus = $state.raw<Component<{ onsearchsettings: () => void }> | null>(null);
  function openSearchSettings() {
    handleNativeSection("settings.section.search");
    void browserPage.open("settings");
  }
  onMount(() => {
    let disposed = false;

    // Each async initializer performs its synchronous setup before its first
    // await. In particular, tabs installs every scoped projection listener
    // before bootstrap can ask native code for a snapshot.
    const themeReady = theme.init();

    // Runtime status is emitted by the same actor-ordered bootstrap that
    // supplies tabs, so its listener must exist before tabs starts bootstrap.
    const toolsReady = tools.init();
    const browserPageReady = browserPage.init();
    const preferencesReady = preferences.init();
    const runtimeReady = runtime.init();
    void updateNotices.init();
    // Native offers the player with the same bootstrap that supplies tabs.
    void mediaPlayer.init();
    void pagePasswords.init();
    void focus.init();
    const extensionsReady = extensions.init();
    void webext.refresh();
    const stopAccess = webext.listenForAccess();
    const stopStoreClicks = webext.listenForStoreClicks();
    const stopDrops = webext.listenForDrops(() => browserPage.currentPage() !== "work");
    const pagePermissionsReady = pagePermissions.init();

    // Rasters are emitted immediately before the projection that references
    // them, so this listener must exist before tabs asks native to bootstrap.
    const faviconsReady = favicons.init();
    // The initial tab snapshot also projects the restored browser-owned page.
    const tabsReady = browserPageReady.then(() => tabs.init());
    const sidebarReady = sidebar.init();
    const tabLayoutReady = tabLayout.init();
    const uiEventsReady = ui.init();
    void keymap.init();
    // An embedder (a test) may have provided its own port already.
    const ownsImport = !browserImport.available();
    if (ownsImport) browserImport.provide(nativeImportAdapter());
    void operations.init();
    void blocker.init();
    void layout.init();
    document.addEventListener("keydown", handleKeydown);

    void (async () => {
      try {
        await Promise.all([
          toolsReady,
          browserPageReady,
          preferencesReady,
          themeReady,
          runtimeReady,
          extensionsReady,
          pagePermissionsReady,
          faviconsReady,
          tabsReady,
          uiEventsReady,
          sidebarReady,
          tabLayoutReady,
        ]);
        if (disposed) return;
        await applyLanguage(preferences.value("ui.language"));
        if (disposed) return;

        // A hidden native window can suspend animation frames indefinitely.
        // Resolve style/layout synchronously before admitting native reveal.
        void document.documentElement.getBoundingClientRect();
        void getComputedStyle(document.body).backgroundColor;
        if (!(await commands.uiReady())) {
          throw new Error("native startup gate rejected UI");
        }
        motion.reveal();
        requestIdleCallback(
          () =>
            void loadMenus().then(
              (module) => {
                if (!disposed) Menus = module.default;
              },
              () => {},
            ),
          { timeout: 3_000 },
        );
      } catch {
        // Native owns the fail-closed watchdog. Keep attacker-controlled page
        // data and native internals out of this static diagnostic.
        console.error("trusted UI initialization failed");
      }
    })();

    return () => {
      disposed = true;
      theme.dispose();
      browserPage.dispose();
      tools.dispose();
      motion.dispose();
      preferences.dispose();
      operations.dispose();
      blocker.dispose();
      updateNotices.dispose();
      runtime.dispose();
      mediaPlayer.dispose();
      pagePasswords.dispose();
      focus.dispose();
      extensions.dispose();
      pagePermissions.dispose();
      void stopAccess.then((stop) => stop());
      void stopStoreClicks.then((stop) => stop());
      void stopDrops.then((stop) => stop());
      favicons.dispose();
      tabs.dispose();
      tabLayout.dispose();
      ui.dispose();
      keymap.dispose();
      findInPage.dispose();
      if (ownsImport) browserImport.provide(null);
      layout.dispose();
      document.removeEventListener("keydown", handleKeydown);
    };
  });
</script>

<div class="contents" inert={consentActive}>
  <Shell />
  <Dividers />
  {#if QuickPreview && layout.preview()}<QuickPreview look={layout.preview()!} />{/if}
</div>
{#if webext.review() !== null}
  <WebExtensionReview review={webext.review()!} />
{:else if webext.accessRequest() !== null}
  {#key webext.accessRequest()!.request}
    <WebExtensionAccessPrompt request={webext.accessRequest()!} />
  {/key}
{:else if pagePermissionSheet !== null}
  {#key `${pagePermissionSheet.profile_id}:${pagePermissionSheet.item_id}:${pagePermissionSheet.request_id}`}
    <PagePermissionPrompt prompt={pagePermissionSheet} />
  {/key}
{:else if webext.error() !== null && browserPage.currentPage() !== "extensions"}
  <WebExtensionFailure />
{/if}
{#if Menus}<Menus onsearchsettings={openSearchSettings} />{/if}
