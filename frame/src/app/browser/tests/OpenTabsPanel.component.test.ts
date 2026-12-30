import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { flushSync } from "svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { revision, tabFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { applyLanguage } from "$shared/lib/locale.svelte";
import { tabTitle } from "$features/tabs";
import { loadOpenTabsPanel } from "$features/tools";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsBootstrap: async () => {} });
});

afterEach(async () => {
  tabs.dispose();
  await applyLanguage("en");
});

test("a new tab is listed in the interface language, a page by its own title", async () => {
  await applyLanguage("ru");
  await tabs.init();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(1),
    profile: null,
    spaces: [],
    active_space_id: null,
    nodes: [],
    tabs: [
      tabFixture({ id: "n", title: "New Tab", url: null }),
      tabFixture({ id: "a", title: "Docs" }),
    ],
    active: "a",
    split_group: null,
  });
  flushSync();
  const { default: OpenTabsPanel } = await loadOpenTabsPanel();
  const { container } = await render(OpenTabsPanel, { title: tabTitle, onclose: vi.fn() });
  const names = [...container.querySelectorAll(".folio-row")].map((row) => row.textContent?.trim());
  expect(names).toEqual(["Новая вкладка", "Docs"]);
});
