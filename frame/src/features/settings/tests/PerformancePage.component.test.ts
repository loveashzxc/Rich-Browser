import { expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { preferences } from "$domain/preferences";
import PerformancePage from "../components/sections/PerformancePage.svelte";

const saveState = vi.hoisted(() => ({
  failed: false,
  mode: "balanced",
  custom: "5,30,2,24,1,256,3",
}));

vi.mock("$domain/preferences", () => ({
  preferences: {
    value: (key: string) =>
      ({
        "performance.sleep": "true",
        "performance.after": "15",
        "performance.memory": saveState.mode,
        "performance.custom": saveState.custom,
        "performance.exceptions": "kept.example",
      })[key],
    saving: () => false,
    saveFailed: vi.fn(() => saveState.failed),
    set: vi.fn().mockResolvedValue(undefined),
    setPerformanceMode: vi.fn().mockResolvedValue(undefined),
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

test("choosing Eco atomically writes mode and discard delay in one call", async () => {
  const baseline = vi.mocked(preferences.setPerformanceMode).mock.calls.length;
  const setBaseline = vi.mocked(preferences.set).mock.calls.length;
  const screen = await render(PerformancePage);
  await screen.getByText("Balance", { exact: true }).first().click();
  await screen.getByRole("option", { name: "Eco" }).click();
  await vi.waitFor(() =>
    expect(preferences.setPerformanceMode).toHaveBeenCalledWith("save-memory", "10"),
  );
  const modeCalls = vi.mocked(preferences.setPerformanceMode).mock.calls.slice(baseline);
  expect(modeCalls).toHaveLength(1);
  // No separate sequential writes for the pair: atomicity is the backend's
  // single transaction, not frame-side ordering.
  const pairWrites = vi
    .mocked(preferences.set)
    .mock.calls.slice(setBaseline)
    .filter(([key]) => key === "performance.memory" || key === "performance.after");
  expect(pairWrites).toHaveLength(0);
});

test("choosing Auto atomically writes the auto mode with the Balance delay", async () => {
  const baseline = vi.mocked(preferences.setPerformanceMode).mock.calls.length;
  const screen = await render(PerformancePage);
  await screen.getByText("Balance", { exact: true }).first().click();
  await screen.getByRole("option", { name: "Auto" }).click();
  await vi.waitFor(() => expect(preferences.setPerformanceMode).toHaveBeenCalledWith("auto", "30"));
  const modeCalls = vi.mocked(preferences.setPerformanceMode).mock.calls.slice(baseline);
  expect(modeCalls).toHaveLength(1);
});

test("choosing Custom shows its controls and reset restores Balance defaults", async () => {
  saveState.mode = "custom";
  saveState.custom = "2,15,4,16,0,128,5";
  const screen = await render(PerformancePage);
  expect(screen.container.textContent).toContain("Warm tabs kept ready");
  expect(screen.container.textContent).toContain("Resident tab limit");
  await screen.getByRole("button", { name: "Reset Custom to Balance defaults" }).click();
  await vi.waitFor(() =>
    expect(preferences.setPerformanceMode).toHaveBeenCalledWith(
      "custom",
      "30",
      "5,30,2,24,1,256,3",
    ),
  );
  saveState.mode = "balanced";
  saveState.custom = "5,30,2,24,1,256,3";
});

test("a failed atomic mode write leaves no partial pair writes", async () => {
  saveState.failed = false;
  const setBaseline = vi.mocked(preferences.set).mock.calls.length;
  vi.mocked(preferences.setPerformanceMode).mockImplementation(async () => {
    saveState.failed = true;
  });
  const screen = await render(PerformancePage);
  await screen.getByText("Balance", { exact: true }).first().click();
  await screen.getByRole("option", { name: "Eco" }).click();
  await vi.waitFor(() =>
    expect(preferences.setPerformanceMode).toHaveBeenCalledWith("save-memory", "10"),
  );
  await new Promise((resolve) => setTimeout(resolve, 300));
  const pairWrites = vi
    .mocked(preferences.set)
    .mock.calls.slice(setBaseline)
    .filter(([key]) => key === "performance.memory" || key === "performance.after");
  expect(pairWrites).toHaveLength(0);
  saveState.failed = false;
  vi.mocked(preferences.setPerformanceMode).mockResolvedValue(undefined);
});
