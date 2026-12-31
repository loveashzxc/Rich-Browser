import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import VideoWindowSites from "../components/VideoWindowSites.svelte";

const native = vi.hoisted(() => ({
  sites: null as string | null,
  set: vi.fn(async (_key: string, _value: string) => ({ accepted: true, operation_id: null })),
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    settingGet: async (key: string) => (key === "tabs.video-window-off" ? native.sites : null),
    settingSet: native.set,
  });
});

afterEach(() => preferences.dispose());

test("a site where the window was turned off can be allowed again", async () => {
  native.sites = "film.example\nvideo.example";
  await preferences.init();
  const screen = await render(VideoWindowSites);
  await expect.element(screen.getByText("video.example")).toBeVisible();
  await screen.getByRole("button", { name: "Remove film.example" }).click();
  await expect
    .poll(() => native.set.mock.calls)
    .toEqual([["tabs.video-window-off", "video.example"]]);
});

test("without such sites there is nothing to show", async () => {
  native.sites = null;
  await preferences.init();
  const screen = await render(VideoWindowSites);
  expect(screen.container.textContent?.trim()).toBe("");
});
