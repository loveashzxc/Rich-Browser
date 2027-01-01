import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { flushSync } from "svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision } from "$shared/testing/fixtures";
import { notesTestServer } from "$shared/testing/notes/server";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { preferences } from "$domain/preferences";
import * as toolHost from "$session/tools.svelte";
import * as tabLayout from "$session/tab-layout.svelte";
import Shell from "../Shell.svelte";

const native = vi.hoisted(() => ({ notes: vi.fn(), layout: "horizontal" }));

vi.mock("$shared/platform", () => ({ IS_MAC: false, IS_WINDOWS: true }));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    sidebarSetWidth: async () => {},
    sidebarSetHidden: async () => {},
    sidebarPeek: async () => {},
    tabLayoutSet: async () => {},
    surfaceRimSet: async () => {},
    panelOverlaySet: async () => {},
    noteCall: native.notes,
    profilesGet: async () => ({ status: "error", data: null }) as never,
    webExtensionList: async () => ({ status: "ok", data: [] }) as never,
    searchShortcutDefaults: async () => [],
    settingGet: async (key: string) => (key === "ui.tab-layout" ? native.layout : null),
    settingSet: async () => ({ accepted: true, operation_id: "0000000000000001" }),
  });
});

afterEach(() => {
  toolHost.close();
  surface.dispose();
  tabs.dispose();
  tabLayout.dispose();
  preferences.dispose();
});

let profiles = 0;
async function notesPanel(layout: "horizontal" | "vertical", count: number) {
  native.layout = layout;
  const id = `01J9ZQ3V6Q4M8Y2K7T5R1N0F${String(++profiles).padStart(2, "0")}`;
  const notes = notesTestServer(id);
  native.notes.mockImplementation(notes.call);
  for (let index = 0; index < count; index++)
    notes.seed(`# Note ${index + 1}\n\nWhat note ${index + 1} says.\n`, {
      modified_at: String(Date.now() - index * 60_000),
    });
  await page.viewport(1100, 700);
  await surface.init();
  await tabs.init();
  await preferences.init();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(profiles),
    profile: { id, name: "Personal", kind: "default" },
    spaces: [],
    active_space_id: null,
    nodes: [{ id: "a", parent_id: null, section: "today", kind: { type: "tab", tab_id: "a" } }],
    tabs: [tabFixture({ id: "a", title: "Tab a" })],
    active: "a",
    split_group: null,
  });
  const screen = await render(Shell);
  tabLayout.adopt();
  await tabLayout.init();
  flushSync();
  toolHost.open("notes");
  await expect
    .poll(() => screen.container.querySelector(".folio-panel .notes"), { timeout: 5000 })
    .not.toBeNull();
  return screen;
}

const box = (selector: string) =>
  document.querySelector<HTMLElement>(`.folio-panel ${selector}`)!.getBoundingClientRect();
const inside = (part: DOMRect) => {
  const panel = document.querySelector(".folio-panel")!.getBoundingClientRect();
  expect(part.top).toBeGreaterThanOrEqual(panel.top);
  expect(part.bottom).toBeLessThanOrEqual(panel.bottom);
  expect(panel.bottom).toBeLessThanOrEqual(window.innerHeight);
};

for (const layout of ["horizontal", "vertical"] as const) {
  test(`the ${layout} chrome's notes panel shows its notes, and one that is open`, async () => {
    const screen = await notesPanel(layout, 3);
    const note = screen.getByRole("option", { name: /^Note 2/u });
    await expect.element(note).toBeInTheDocument();
    // Every row stands whole in the panel, above its foot.
    expect(box(".notes-list").height).toBeGreaterThan(3 * 50);
    inside(note.element().getBoundingClientRect());
    inside(box(".folio-actions"));
    await note.click();
    const text = screen.getByRole("textbox", { name: "Note" });
    await expect.element(text).toBeVisible();
    expect(box(".note-scroll").height).toBeGreaterThan(200);
    inside(box(".folio-actions"));
  });

  test(`many notes scroll inside the ${layout} chrome's panel, and none invites the first`, async () => {
    const many = await notesPanel(layout, 60);
    await expect.element(many.getByRole("option", { name: /^Note 1\b/u })).toBeInTheDocument();
    const list = document.querySelector<HTMLElement>(".folio-panel .note-list-scroller")!;
    expect(list.scrollHeight).toBeGreaterThan(list.clientHeight * 2);
    expect(list.clientHeight).toBeGreaterThan(200);
    // The heading, the search and the foot stay while the list moves.
    const panel = document.querySelector<HTMLElement>(".folio-panel")!;
    expect(panel.scrollHeight).toBeLessThanOrEqual(panel.clientHeight + 1);
    inside(box(".shared-tool-search"));
    inside(box(".folio-actions"));
    await many.unmount();
    toolHost.close();
    tabs.dispose();

    const none = await notesPanel(layout, 0);
    const words = none.getByText("No notes yet");
    await expect.element(words).toBeVisible();
    inside(words.element().getBoundingClientRect());
  });
}
