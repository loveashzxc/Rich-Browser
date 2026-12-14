import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision, spaceFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { preferences } from "$domain/preferences";
import { retryImage } from "$session/newtab-background.svelte";
import Shell from "../Shell.svelte";

vi.mock("$shared/platform", () => ({ IS_WINDOWS: true, IS_MAC: false }));
vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$domain/resources", async (original) => ({
  ...(await original<Record<string, unknown>>()),
  mediaUrl: () => "/src/shared/sky/assets/sky-day.avif",
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabLayoutSet: async () => {},
    settingGet: async () => null,
    sidebarSetWidth: async () => {},
    sidebarSetHidden: async () => {},
  });
});
afterEach(() => {
  surface.dispose();
  tabs.dispose();
  preferences.dispose();
  retryImage();
  delete document.documentElement.dataset.material;
});

test("a chosen picture takes the window's sky glass away, and one that cannot be shown brings it back", async () => {
  await preferences.init();
  await surface.init();
  await tabs.init();
  const fresh = tabFixture({ id: "tab", url: null, title: "", projection_revision: revision(20) });
  emitNativeEvent("itemsChanged", {
    profile: { id: "00000000000000000000000901", name: "Personal", kind: "default" },
    spaces: [spaceFixture("space", "Home")],
    active_space_id: "space",
    nodes: [],
    split_group: null,
    projection_revision: revision(20),
    tabs: [fresh],
    active: fresh.id,
  });
  document.documentElement.dataset.material = "mica";
  const screen = await render(Shell);
  // The new tab draws its picture only once it has a size to ask it at.
  screen.container.style.cssText = "display:block;inline-size:1200px;block-size:800px";
  await expect.poll(() => screen.container.querySelector(".sky-light")).not.toBeNull();
  // The new tab paints its own ground, so the window's glass is never lit beside it.
  expect(screen.container.querySelector(".sky-light[data-shown]")).toBeNull();
  emitNativeEvent("uiCommand", `preference.ui.newtab-image=${"a".repeat(64)}`);
  emitNativeEvent("uiCommand", "preference.ui.newtab-background=image");
  await expect.poll(() => screen.container.querySelector(".sky-light")).toBeNull();
  expect(document.documentElement.dataset.material).toBe("mica");
  await expect.poll(() => screen.container.querySelector(".newtab img")).not.toBeNull();
  screen.container.querySelector(".newtab img")!.dispatchEvent(new Event("error"));
  await expect.poll(() => screen.container.querySelector(".sky-light")).not.toBeNull();
  expect(document.documentElement.dataset.material).toBe("mica");
});
