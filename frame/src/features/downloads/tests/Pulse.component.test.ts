import "$styles/global.css";
import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import { tick } from "svelte";
import { DownloadSession } from "$domain/downloads";
import type { DownloadView } from "$shared/ipc/bindings";
import Stage from "./PulseStage.svelte";
const entry: DownloadView = {
  id: "00000000000000000000000002",
  revision: "00000001",
  created_at: "1",
  filename: "fixture.txt",
  file_kind: "file",
  source: "https://example.com",
  source_is_context: false,
  state: "receiving",
  received: "10",
  total: "100",
  error: null,
  insecure: false,
  can_toggle_transfer: true,
};
test("only new transfers fly, progress aggregates and terminal events settle", async () => {
  const session = new DownloadSession("fixture");
  session.hasSnapshot = true;
  await page.viewport(260, 112);
  document.documentElement.dataset.theme = "light";
  const view = await render(Stage, { session });
  const button = document.querySelector("button")!;
  const animations = () => button.getAnimations({ subtree: true });
  expect(animations()).toHaveLength(0);
  async function frame(name: string, time: number) {
    await tick();
    for (const a of animations()) {
      a.pause();
      a.currentTime = time;
    }
    if (import.meta.env.VITE_PULSE_SHOTS)
      await page.screenshot({ path: import.meta.env.VITE_PULSE_SHOTS + "/" + name + ".png" });
  }
  session.entries = [entry];
  await frame("01-flight", 80);
  expect(animations().length).toBeGreaterThan(0);
  await frame("02-arrival", 380);
  session.entries = [
    { ...entry, received: "50" },
    { ...entry, id: "2", received: "50" },
  ];
  await frame("03-progress", 820);
  expect(button.querySelector("i")?.style.width).toBe("11px");
  expect(button.querySelector("b")?.textContent).toBe("2");
  session.entries = [{ ...entry, state: "completed" }];
  await frame("04-complete", 60);
  expect(button.querySelector("i")).toBeNull();
  session.entries = [entry];
  await tick();
  session.entries = [{ ...entry, state: "interrupted" }];
  await frame("05-error", 60);
  await view.unmount();
});
