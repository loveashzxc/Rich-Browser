import "$styles/global.css";
import { beforeEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { tabFixture, revision, spaceFixture } from "$shared/testing/fixtures";
import { tabs } from "$domain/tabs";
import { preferences } from "$domain/preferences";
import NewTabHost from "./NewTabHost.svelte";

const native = vi.hoisted(() => ({ luma: vi.fn(), picture: "" }));
vi.mock("$domain/resources", async (original) => ({
  ...(await original<typeof import("$domain/resources")>()),
  mediaUrl: () => native.picture,
  lumaUrl: native.luma,
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ tabsBootstrap: async () => {} });
});

/** A 160 by 100 picture: one grey, or a board of black and white squares. */
function painted(fill: string | "busy") {
  const canvas = document.createElement("canvas");
  [canvas.width, canvas.height] = [160, 100];
  const context = canvas.getContext("2d")!;
  context.fillStyle = fill === "busy" ? "#000" : fill;
  context.fillRect(0, 0, 160, 100);
  if (fill === "busy") {
    context.fillStyle = "#fff";
    for (let x = 0; x < 160; x += 4)
      for (let y = 0; y < 100; y += 4) if ((x + y) % 8 === 0) context.fillRect(x, y, 4, 4);
  }
  return canvas.toDataURL();
}

let chosen = 0;
function choose(url: string) {
  native.picture = url;
  native.luma.mockReturnValue(url);
  const digest = (++chosen).toString(16).padStart(64, "0");
  emitNativeEvent("uiCommand", `preference.ui.newtab-image=${digest}`);
  emitNativeEvent("uiCommand", "preference.ui.newtab-background=image");
}

beforeEach(async () => {
  await page.viewport(1200, 800);
  native.luma.mockReset();
  await tabs.init();
  await preferences.init();
  emitNativeEvent("itemsChanged", {
    projection_revision: revision(20 + chosen),
    profile: { id: "p", name: "P", kind: "default" as const },
    spaces: [spaceFixture("space", "Home")],
    active_space_id: "space",
    nodes: [],
    tabs: [tabFixture({ id: "new", title: "", url: null })],
    active: "new",
    split_group: null,
  } as never);
  emitNativeEvent("uiCommand", "preference.ui.newtab-background=sky");
});

async function open() {
  const screen = await render(NewTabHost);
  screen.container.style.cssText = "width:1200px;block-size:800px;position:relative;";
  return { screen, page: () => screen.container.querySelector<HTMLElement>(".newtab")! };
}

const read = (element: HTMLElement) => {
  const [mark, caption] = (element.dataset.contrast ?? "0 0").split(" ").map(Number);
  return { tone: element.dataset.ink, shadow: "shadow" in element.dataset, mark, caption };
};

for (const theme of ["dark", "light"])
  test(`the name answers to the picture under it in the ${theme} theme`, async () => {
    document.documentElement.dataset.theme = theme;
    const view = await open();
    for (const [name, fill, tone] of [
      ["dark", "#101418", "light"],
      ["light", "#f4f4f0", "dark"],
      ["mid", "#808080", undefined],
      ["busy", "busy", undefined],
    ] as const) {
      choose(painted(fill));
      await vi.waitFor(() => expect(read(view.page()).caption).toBeGreaterThan(0));
      const found = read(view.page());
      if (tone) expect(found.tone, name).toBe(tone);
      // Bare ink either reads, or a halo of the other tone holds it.
      expect(found.shadow, `${name} ${JSON.stringify(found)}`).toBe(
        found.caption! < 4.5 || found.mark! < 3,
      );
      if (name !== "busy") expect(found.shadow, name).toBe(false);
      else expect(found.shadow, name).toBe(true);
      const caption = view.page().querySelector(".identity span")!;
      expect(getComputedStyle(caption).color).toBe(
        found.tone === "light" ? "rgb(245, 245, 247)" : "rgb(24, 24, 27)",
      );
      expect(getComputedStyle(caption).textShadow === "none").toBe(!found.shadow);
      emitNativeEvent("uiCommand", "preference.ui.newtab-background=sky");
      await vi.waitFor(() => expect(view.page().dataset.ink).toBeUndefined());
    }
    delete document.documentElement.dataset.theme;
  });

test("one copy is read for a picture, however often the page opens", async () => {
  choose(painted("#101418"));
  const first = await open();
  await vi.waitFor(() => expect(read(first.page()).caption).toBeGreaterThan(0));
  await first.screen.unmount();
  const again = await open();
  // Already read: dressed within the first frames, with no second request.
  await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  expect(read(again.page()).caption).toBeGreaterThan(0);
  expect(native.luma).toHaveBeenCalledTimes(1);
});

test("a copy that cannot be read keeps the picture and the readable fallback", async () => {
  const refused = vi
    .spyOn(CanvasRenderingContext2D.prototype, "getImageData")
    .mockImplementation(() => {
      throw new DOMException("tainted", "SecurityError");
    });
  const fallback = { tone: "light", shadow: true, mark: 0, caption: 0 };
  choose(painted("#f4f4f0"));
  const view = await open();
  await vi.waitFor(() => expect(refused).toHaveBeenCalled());
  expect(read(view.page())).toEqual(fallback);
  refused.mockRestore();

  choose(painted("#f4f4f0"));
  native.luma.mockReturnValue("/no-such-copy.png");
  await vi.waitFor(() => expect(native.luma).toHaveBeenCalledTimes(2));
  await new Promise((done) => setTimeout(done, 300));
  expect(read(view.page())).toEqual(fallback);
  expect(view.page().classList.contains("wall")).toBe(true);
});

test("without a picture nothing is asked for and nothing changes", async () => {
  const view = await open();
  expect(view.page().classList.contains("wall")).toBe(false);
  expect(view.page().dataset.ink).toBeUndefined();
  expect(native.luma).not.toHaveBeenCalled();
});
