import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import PerformancePage from "../components/sections/PerformancePage.svelte";

const saveState = vi.hoisted(() => ({ failed: false }));

vi.mock("$domain/preferences", () => ({
  preferences: {
    value: (key: string) =>
      ({
        "performance.sleep": "true",
        "performance.after": "15",
        "performance.memory": "balanced",
        "performance.exceptions": "kept.example",
      })[key],
    saving: () => false,
    saveFailed: vi.fn(() => saveState.failed),
    set: vi.fn().mockResolvedValue(undefined),
  },
}));

test("performance controls dispatch durable settings and normalize awake sites", async () => {
  const screen = await render(PerformancePage);
  await screen.getByRole("switch", { name: "Put inactive tabs to sleep" }).click();
  expect(preferences.set).toHaveBeenCalledWith("performance.sleep", "false");
  await screen.getByLabelText("URL").fill("https://www.Example.com/a");
  await screen.getByRole("button", { name: "Add", exact: true }).click();
  expect(preferences.set).toHaveBeenCalledWith(
    "performance.exceptions",
    "kept.example\nexample.com",
  );
  await screen.getByRole("button", { name: "Remove kept.example" }).click();
  expect(preferences.set).toHaveBeenCalledWith("performance.exceptions", "");
  expect(screen.container.textContent).not.toContain("Preview");
});

test("choosing Eco writes its discard delay before the mode itself", async () => {
  const screen = await render(PerformancePage);
  await screen.getByText("Balance", { exact: true }).first().click();
  await screen.getByRole("option", { name: "Eco" }).click();
  await vi.waitFor(() =>
    expect(preferences.set).toHaveBeenCalledWith("performance.memory", "save-memory"),
  );
  const calls = vi.mocked(preferences.set).mock.calls;
  const afterAt = calls.findIndex(([key, value]) => key === "performance.after" && value === "10");
  const modeAt = calls.findIndex(
    ([key, value]) => key === "performance.memory" && value === "save-memory",
  );
  expect(afterAt).toBeGreaterThanOrEqual(0);
  expect(modeAt).toBeGreaterThan(afterAt);
});

test("a failed discard-delay write keeps the old mode untouched", async () => {
  saveState.failed = false;
  const baseline = vi.mocked(preferences.set).mock.calls.length;
  vi.mocked(preferences.set).mockImplementation(async (key: string) => {
    if (key === "performance.after") saveState.failed = true;
  });
  const screen = await render(PerformancePage);
  await screen.getByText("Balance", { exact: true }).first().click();
  await screen.getByRole("option", { name: "Eco" }).click();
  await vi.waitFor(() => expect(preferences.set).toHaveBeenCalledWith("performance.after", "10"));
  // Give the mode write every chance to (wrongly) happen, then assert it did not.
  await new Promise((resolve) => setTimeout(resolve, 300));
  const modeCalls = vi
    .mocked(preferences.set)
    .mock.calls.slice(baseline)
    .filter(([key]) => key === "performance.memory");
  expect(modeCalls).toHaveLength(0);
  saveState.failed = false;
  vi.mocked(preferences.set).mockResolvedValue(undefined);
});

test("a failed mode write restores the previous discard delay", async () => {
  saveState.failed = false;
  const baseline = vi.mocked(preferences.set).mock.calls.length;
  vi.mocked(preferences.set).mockImplementation(async (key: string) => {
    saveState.failed = key === "performance.memory";
  });
  const screen = await render(PerformancePage);
  await screen.getByText("Balance", { exact: true }).first().click();
  await screen.getByRole("option", { name: "Eco" }).click();
  await vi.waitFor(() => expect(preferences.set).toHaveBeenCalledWith("performance.after", "15"));
  const calls = vi.mocked(preferences.set).mock.calls.slice(baseline);
  const rollbackAt = calls.findIndex(
    ([key, value]) => key === "performance.after" && value === "15",
  );
  const modeAt = calls.findIndex(
    ([key, value]) => key === "performance.memory" && value === "save-memory",
  );
  expect(modeAt).toBeGreaterThanOrEqual(0);
  expect(rollbackAt).toBeGreaterThan(modeAt);
  saveState.failed = false;
  vi.mocked(preferences.set).mockResolvedValue(undefined);
});
