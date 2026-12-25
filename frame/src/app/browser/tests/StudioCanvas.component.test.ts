import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision, spaceFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { surface } from "$domain/surface";
import { preferences } from "$domain/preferences";
import Shell from "../Shell.svelte";

vi.mock("../WorkWorkspace.svelte", async () => await import("./StageStub.svelte"));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    pagePermissionCardHost: async () => {},
    tabsBootstrap: async () => {},
    tabLayoutSet: async () => {},
    surfaceRimSet: async () => {},
    panelOverlaySet: async () => {},
  });
});
afterEach(() => {
  surface.dispose();
  tabs.dispose();
  preferences.dispose();
});

const coloured = JSON.stringify({
  v: 1,
  colors: ["#3a5bff"],
  points: [
    [14, 24],
    [55, 82],
    [89, 20],
  ],
  strength: 36,
});

test("the Studio colour is worn on the new tab alone, outside a split", async () => {
  await surface.init();
  await tabs.init();
  await preferences.init();
  const page = tabFixture();
  const fresh = tabFixture({ id: "tab-2", url: null, title: "" });
  let at = 10;
  const show = (active: string, split: string[] | null = null) =>
    emitNativeEvent("itemsChanged", {
      projection_revision: revision(++at),
      profile: { id: "profile", name: "Personal", kind: "default" as const },
      spaces: [spaceFixture("space", "Home")],
      active_space_id: "space",
      nodes: [],
      tabs: [page, fresh],
      active,
      split_group: split
        ? { orientation: "row", ratio: 0.5, members: split, members_truncated: false }
        : null,
    } as never);
  show(fresh.id);
  const screen = await render(Shell);
  const shell = screen.container.querySelector(".shell")!;
  const canvas = () => shell.hasAttribute("data-canvas");
  const band = shell.querySelector(".top-chrome")!;
  expect(canvas()).toBe(false);

  // Without the colour the chrome and the new tab still share one ground.
  await expect.poll(() => shell.querySelector(".newtab")).not.toBeNull();
  const ground = () => getComputedStyle(shell, "::before");
  await expect.poll(() => ground().opacity).toBe("1");
  expect(ground().backgroundColor).toBe(
    getComputedStyle(shell.querySelector(".newtab")!).backgroundColor,
  );
  show(page.id);
  await expect.poll(() => shell.hasAttribute("data-plain-newtab")).toBe(false);
  show(fresh.id, [page.id, fresh.id]);
  await expect.poll(() => shell.querySelector(".newtab")).not.toBeNull();
  expect(shell.hasAttribute("data-plain-newtab")).toBe(false);
  show(fresh.id);

  emitNativeEvent("uiCommand", `preference.ui.folio-colors=${coloured}`);
  await expect.poll(canvas).toBe(true);
  await expect.poll(() => shell.querySelector(".newtab.canvas")).not.toBeNull();
  expect(shell.hasAttribute("data-plain-newtab")).toBe(false);
  const newtab = shell.querySelector(".newtab")!;
  expect(getComputedStyle(newtab).backgroundColor).toBe("rgba(0, 0, 0, 0)");
  expect(getComputedStyle(newtab, "::after").content).toBe("none");
  // The band draws no colour of its own, on any page.
  expect(getComputedStyle(band, "::before").content).toBe("none");

  show(page.id);
  await expect.poll(canvas).toBe(false);

  // Its half of a split keeps the colour inside itself.
  show(fresh.id, [page.id, fresh.id]);
  await expect.poll(() => shell.querySelector(".newtab")).not.toBeNull();
  expect(canvas()).toBe(false);
  expect(shell.querySelector(".newtab.canvas")).toBeNull();
});
