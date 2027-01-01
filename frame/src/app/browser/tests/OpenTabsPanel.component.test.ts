import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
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

test("a folder's tabs are one block under its name, and the tab in front stands out", async () => {
  await tabs.init();
  const node = (id: string, parent_id: string | null) => ({
    id,
    parent_id,
    section: "today" as const,
    kind: { type: "tab" as const, tab_id: id },
  });
  const long = "A very long title that has to give way to the folder's own name ".repeat(2);
  const publish = (active: string, at: number) => {
    emitNativeEvent("itemsChanged", {
      projection_revision: revision(at),
      profile: null,
      spaces: [],
      active_space_id: null,
      nodes: [
        node("p", null),
        {
          id: "f",
          parent_id: null,
          section: "today",
          kind: {
            type: "folder",
            name: "Work",
            collapsed: false,
            appearance: { color: "blue", show_title: true },
          },
        },
        node("b", "f"),
        node("c", "f"),
        node("d", null),
      ],
      tabs: ["p", "b", "c", "d"].map((id) =>
        tabFixture({ id, title: id === "b" ? long : `Page ${id}`, url: `https://${id}.test/` }),
      ),
      active,
      split_group: null,
    });
    flushSync();
  };
  publish("d", 5);
  await page.viewport(400, 500);
  const { default: OpenTabsPanel } = await loadOpenTabsPanel();
  const screen = await render(OpenTabsPanel, { title: tabTitle, onclose: vi.fn() });
  const { container } = screen;
  container.style.cssText = "width:336px;background:var(--color-menu)";
  const rows = () => [...container.querySelectorAll<HTMLElement>(".folio-row")];
  expect(rows().map((row) => row.querySelector(".folio-glyph + span")!.textContent)).toEqual([
    "Page p",
    long.trim(),
    "Page c",
    "Page d",
  ]);

  const folder = screen.getByRole("group", { name: "Work" }).element();
  expect([...folder.querySelectorAll(".folio-row")]).toEqual(rows().slice(1, 3));
  const name = folder.querySelector<HTMLElement>(".folder-name")!;
  expect(name.getBoundingClientRect().left).toBeGreaterThanOrEqual(
    rows()[1]!.getBoundingClientRect().right,
  );
  const color = getComputedStyle(name).color;
  expect(getComputedStyle(folder, "::before").backgroundColor).toBe(color);

  const front = rows()[3]!;
  expect(front.getAttribute("aria-current")).toBe("true");
  expect(front.offsetHeight).toBeGreaterThanOrEqual(30);
  expect(getComputedStyle(front).fontWeight).toBe("600");
  expect(getComputedStyle(front, "::before").width).toBe("2px");
  expect(getComputedStyle(rows()[0]!).fontWeight).not.toBe("600");
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    await page
      .elementLocator(container)
      .screenshot({ path: `../../../../../target/u190/look/open-tabs-${theme}.png` });
  }

  container.style.width = "230px";
  expect(name.offsetWidth).toBe(0);
  expect(getComputedStyle(folder, "::before").width).toBe("2px");

  publish("b", 6);
  await expect.poll(() => rows()[1]!.getAttribute("aria-current")).toBe("true");
});
