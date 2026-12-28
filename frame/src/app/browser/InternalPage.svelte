<script lang="ts">
  import LazyView from "$shared/ui/LazyView";
  import { tabs } from "$domain/tabs";
  import { surface as browserPage } from "$domain/surface";
  import * as m from "$shared/i18n/messages";
  import { loadWebExtensionManager } from "$features/webext";
  import { loadTasksPage } from "$features/tasks";
  import { loadTimePage } from "$features/time";
  import { loadLibraryPage } from "$features/library";
  import { loadHistoryPage } from "$features/history";
  import { loadSourcePage } from "$features/source";
  const loadDocumentPage = () => import("$features/local-file");
  const loadWorkWorkspace = () => import("./WorkWorkspace.svelte");
  // Dynamic like the panel's own path to Notes, so the feature's entry is
  // never a startup request.
  const loadNotesPage = () => import("$features/notes").then((notes) => notes.loadNotesPage());
</script>

{#if browserPage.currentPage() === "extensions"}
  <LazyView
    loader={loadWebExtensionManager}
    loadingLabel={m.surface_loading()}
    failureLabel={m.surface_render_failed()}
    retryLabel={m.surface_retry()}>{#snippet children(View)}<View />{/snippet}</LazyView
  >
{:else if browserPage.currentPage() === "work"}
  {#key tabs.profile()?.id}<LazyView
      loader={loadWorkWorkspace}
      loadingLabel={m.surface_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}>{#snippet children(View)}<View />{/snippet}</LazyView
    >{/key}
{:else if browserPage.currentPage() === "notes"}
  {#key tabs.profile()?.id}<LazyView
      loader={loadNotesPage}
      loadingLabel={m.surface_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}
      >{#snippet children(View)}<View
          profile={tabs.profile()?.id ?? ""}
          onclose={() => void browserPage.close()}
        />{/snippet}</LazyView
    >{/key}
{:else if browserPage.currentPage() === "tasks"}
  <LazyView
    loader={loadTasksPage}
    loadingLabel={m.surface_loading()}
    failureLabel={m.surface_render_failed()}
    retryLabel={m.surface_retry()}>{#snippet children(View)}<View />{/snippet}</LazyView
  >
{:else if browserPage.currentPage() === "time"}
  {#key tabs.profile()?.id}<LazyView
      loader={loadTimePage}
      loadingLabel={m.surface_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}>{#snippet children(View)}<View />{/snippet}</LazyView
    >{/key}
{:else if browserPage.currentPage() === "history"}
  <LazyView
    loader={loadHistoryPage}
    loadingLabel={m.surface_loading()}
    failureLabel={m.surface_render_failed()}
    retryLabel={m.surface_retry()}>{#snippet children(View)}<View />{/snippet}</LazyView
  >
{:else if browserPage.currentPage() === "source" || browserPage.currentPage() === "local_file"}
  {#key tabs.activeId()}<LazyView
      loader={browserPage.currentPage() === "local_file" ? loadDocumentPage : loadSourcePage}
      loadingLabel={m.surface_loading()}
      failureLabel={m.surface_render_failed()}
      retryLabel={m.surface_retry()}
      >{#snippet children(View)}<View tab={tabs.activeId() ?? ""} />{/snippet}</LazyView
    >{/key}
{:else}
  <LazyView
    loader={loadLibraryPage}
    loadingLabel={m.surface_loading()}
    failureLabel={m.surface_render_failed()}
    retryLabel={m.surface_retry()}
    >{#snippet children(View)}<View kind="downloads" />{/snippet}</LazyView
  >{/if}
