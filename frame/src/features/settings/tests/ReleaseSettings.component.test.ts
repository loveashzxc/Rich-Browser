import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type { ReleaseAction, ReleaseView } from "$shared/ipc/bindings";
import ReleaseSettings from "../components/ReleaseSettings.svelte";

const native = vi.hoisted(() => ({ release: vi.fn() }));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ releaseUpdate: native.release });
});
afterEach(() => native.release.mockReset());

const view = (phase: ReleaseView["phase"]): ReleaseView => ({
  phase,
  automatic: true,
  later: false,
  version: null,
  ru: [],
  en: [],
  progress: 0,
  error: phase === "failed" ? "network" : null,
});
const check = () => page.getByRole("button", { name: "Check now" });

test("a build without release keys offers no update settings", async () => {
  native.release.mockResolvedValue(null);
  await render(ReleaseSettings);
  await expect.poll(() => native.release.mock.calls.length).toBe(1);
  await expect.element(check()).not.toBeInTheDocument();
});

test.each([
  ["idle", "No newer version found"],
  ["failed", "Update failed"],
] as const)("a check by hand that ends %s says so", async (phase, answer) => {
  native.release.mockImplementation(async (action: ReleaseAction) =>
    view(action === "check" ? "checking" : "idle"),
  );
  await render(ReleaseSettings);
  await expect.element(check()).toBeVisible();
  await expect.element(page.getByText(answer)).not.toBeInTheDocument();
  await check().click();
  window.dispatchEvent(new CustomEvent("rich:release", { detail: view(phase) }));
  await expect.element(page.getByText(answer)).toBeVisible();
});
