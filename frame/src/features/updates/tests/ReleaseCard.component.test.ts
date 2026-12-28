import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { ReleaseView } from "$shared/ipc/bindings";
import ReleaseCard from "../components/ReleaseCard.svelte";

const send = vi.hoisted(() => vi.fn());
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ releaseUpdate: send });
});
vi.mock("$session/tab-layout.svelte", () => ({ showRequestPanel: vi.fn(), hidePanel: vi.fn() }));

const view: ReleaseView = {
  automatic: true,
  phase: "available",
  progress: 0,
  error: null,
  later: false,
  version: "1.10.0",
  ru: ["Изменения"],
  en: ["<b>Plain text</b>"],
};
beforeEach(() => {
  send.mockReset().mockResolvedValue(view);
});

test("signed notes remain text and download requires a click", async () => {
  const screen = await render(ReleaseCard, { view });
  await screen.getByRole("button", { name: "What’s new" }).click();
  await expect.element(screen.getByText("<b>Plain text</b>")).toBeVisible();
  expect(screen.container.querySelector("b")).toBeNull();
  expect(send).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Update", exact: true }).click();
  expect(send).toHaveBeenCalledExactlyOnceWith("download");
});
test("the ready card warns before the restart and offers later", async () => {
  const screen = await render(ReleaseCard, { view: { ...view, phase: "ready" } });
  await expect.element(screen.getByText(/Private tabs won’t be restored/)).toBeVisible();
  await screen.getByRole("button", { name: "Later" }).click();
  expect(send).toHaveBeenCalledExactlyOnceWith("later");
});
test("a deferred release can be reopened without starting the installer", async () => {
  const screen = await render(ReleaseCard, { view: { ...view, later: true }, menu: true });
  await screen.getByRole("menuitem", { name: "Update to 1.10.0" }).click();
  expect(send).toHaveBeenCalledExactlyOnceWith("show");
});
