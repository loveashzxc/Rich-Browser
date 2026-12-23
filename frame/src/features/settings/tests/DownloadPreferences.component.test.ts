import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import type { DownloadCall, DownloadPreferences as Prefs } from "$shared/ipc/bindings";
import DownloadPreferences from "../components/DownloadPreferences.svelte";

const profileA = "01J00000000000000000000001";
const profileB = "01J00000000000000000000002";

const native = vi.hoisted(() => ({
  profile: "01J00000000000000000000001",
  stored: new Map<string, Prefs>(),
  calls: [] as { profile: string; call: DownloadCall }[],
  failing: false,
}));

vi.mock("$domain/tabs", () => ({
  tabs: { profile: () => ({ id: native.profile }) },
}));
vi.mock("$shared/ipc/native-events", () => ({
  events: { downloadsChanged: { listen: () => Promise.resolve(() => {}) } },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    downloadCall: async (profile: string, call: DownloadCall) => {
      native.calls.push({ profile, call });
      if (
        native.failing &&
        (call.kind === "set_ask_destination" || call.kind === "set_warn_dangerous_types")
      )
        return { kind: "error", error: "unavailable" };
      const current =
        native.stored.get(profile) ??
        ({
          ask_destination: false,
          directory: null,
          directory_identity: null,
          warn_dangerous_types: true,
          sort_into_folders: false,
        } satisfies Prefs);
      if (call.kind === "set_ask_destination") current.ask_destination = call.enabled;
      if (call.kind === "set_warn_dangerous_types") current.warn_dangerous_types = call.enabled;
      if (call.kind === "set_sort_into_folders") current.sort_into_folders = call.enabled;
      native.stored.set(profile, current);
      return {
        kind: "preferences",
        preferences: { ...current },
        supported: true,
        site_downloads_require_confirmation: false,
      };
    },
  });
});

function seed(profile: string, prefs: Partial<Prefs>) {
  native.stored.set(profile, {
    ask_destination: false,
    directory: null,
    directory_identity: null,
    warn_dangerous_types: true,
    sort_into_folders: false,
    ...prefs,
  });
}

beforeEach(() => {
  native.profile = profileA;
  native.stored.clear();
  native.calls = [];
  native.failing = false;
});

test("the two download switches are independent and start from confirmed values", async () => {
  seed(profileA, { ask_destination: true, warn_dangerous_types: false });
  const screen = await render(DownloadPreferences);

  const ask = screen.getByRole("switch", { name: "Ask where to save each file" });
  const warn = screen.getByRole("switch", {
    name: "Warn about potentially dangerous file types",
  });
  await expect.element(ask).toHaveAttribute("aria-checked", "true");
  await expect.element(warn).toHaveAttribute("aria-checked", "false");
  await expect
    .element(
      screen.getByText(
        "Ask for confirmation before saving executable and other potentially dangerous files.",
      ),
    )
    .toBeVisible();

  await warn.click();
  await expect.element(warn).toHaveAttribute("aria-checked", "true");
  // The destination switch and the stored choice did not move with it.
  await expect.element(ask).toHaveAttribute("aria-checked", "true");
  expect(native.stored.get(profileA)).toMatchObject({
    ask_destination: true,
    warn_dangerous_types: true,
  });
  expect(native.calls).toContainEqual({
    profile: profileA,
    call: { kind: "set_warn_dangerous_types", enabled: true },
  });

  await ask.click();
  await expect.element(ask).toHaveAttribute("aria-checked", "false");
  await expect.element(warn).toHaveAttribute("aria-checked", "true");
  expect(native.stored.get(profileA)).toMatchObject({
    ask_destination: false,
    warn_dangerous_types: true,
  });
});

test("a failed save leaves the confirmed switch state untouched", async () => {
  seed(profileA, { ask_destination: false, warn_dangerous_types: true });
  const screen = await render(DownloadPreferences);
  const warn = screen.getByRole("switch", {
    name: "Warn about potentially dangerous file types",
  });
  await expect.element(warn).toHaveAttribute("aria-checked", "true");

  native.failing = true;
  await warn.click();
  await expect.poll(() => native.calls.length).toBeGreaterThan(0);
  // No confirmed response arrived, so the control shows the stored value.
  await expect.element(warn).toHaveAttribute("aria-checked", "true");
  expect(native.stored.get(profileA)?.warn_dangerous_types).toBe(true);
});

test("profiles keep opposite warning choices apart", async () => {
  seed(profileA, { warn_dangerous_types: true });
  seed(profileB, { warn_dangerous_types: false });

  const first = await render(DownloadPreferences);
  const warnA = first.getByRole("switch", {
    name: "Warn about potentially dangerous file types",
  });
  await expect.element(warnA).toHaveAttribute("aria-checked", "true");
  await first.unmount();

  native.profile = profileB;
  const second = await render(DownloadPreferences);
  await expect
    .element(second.getByRole("switch", { name: "Warn about potentially dangerous file types" }))
    .toHaveAttribute("aria-checked", "false");
  await expect.element(page.getByRole("heading", { name: "Downloads" })).toBeVisible();
});

test("sorting into folders is off until switched on", async () => {
  seed(profileA, {});
  const screen = await render(DownloadPreferences);
  const sort = screen.getByRole("switch", { name: "Sort files into folders" });
  await expect.element(sort).toHaveAttribute("aria-checked", "false");
  await sort.click();
  await expect.element(sort).toHaveAttribute("aria-checked", "true");
  expect(native.stored.get(profileA)).toMatchObject({ sort_into_folders: true });
});
