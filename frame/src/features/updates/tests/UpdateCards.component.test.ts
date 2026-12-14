import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import type { RuntimeStatus } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { runtime } from "$domain/runtime";
import { updateNotices } from "..";
import UpdateCards from "../components/UpdateCards.svelte";
import UpdateGlyph from "../components/UpdateGlyph.svelte";

const native = vi.hoisted(() => ({
  stored: {} as Record<string, string>,
  about: vi.fn(async () => ({ version: "1.0.1", os: "Windows 11", arch: "x86_64" })),
  relaunch: vi.fn(async () => true),
  appRelaunch: vi.fn(async () => true),
  openUrl: vi.fn(async () => ({ accepted: true, operation_id: null })),
  settingSet: vi.fn(async (_key: string, _value: string) => ({
    accepted: true,
    operation_id: null,
  })),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    appRelaunch: native.appRelaunch,
    aboutInfo: native.about,
    settingGet: async (key: string) => native.stored[key] ?? null,
    settingSet: native.settingSet,
    browserOpenUrl: native.openUrl,
  });
});

const clear: RuntimeStatus = {
  restart_required: false,
  restart_reason: null,
  session_set_aside: false,
  user_content_degraded_scope_count: 0,
  security_advisories: [],
};

async function start(
  stored: Record<string, string>,
  advisories: RuntimeStatus["security_advisories"] = [],
) {
  native.stored = stored;
  await runtime.init();
  emitNativeEvent("runtimeStatusChanged", { ...clear, security_advisories: advisories });
  await updateNotices.init();
}

beforeEach(() => {
  vi.clearAllMocks();
});
afterEach(() => {
  updateNotices.dispose();
  runtime.dispose();
});

test("a changed product version never offers an upstream release", async () => {
  await start({ "notice.seen-version": "0.9.0" });
  expect(updateNotices.current()).toEqual({ pill: null, card: null });
  expect(native.openUrl).not.toHaveBeenCalled();
});

test("a security warning in the profile menu opens About and dismisses the notice", async () => {
  await start({ "notice.seen-version": "1.0.0" }, [
    { kind: "update_recommended", update_target: "operating_system" },
  ]);
  const onabout = vi.fn();
  const screen = await render(UpdateGlyph, { props: { onabout, menu: true } });
  await screen.getByRole("menuitem", { name: /security updates/ }).click();
  expect(onabout).toHaveBeenCalledOnce();
  await expect.poll(() => updateNotices.current().card).toBeNull();
});

test("a platform security update comes first and returns only with a newer Rich Browser", async () => {
  await start({ "notice.seen-version": "1.0.0" }, [
    { kind: "review_overdue", update_target: "zephium" },
    { kind: "update_recommended", update_target: "operating_system" },
  ]);
  const screen = await render(UpdateCards);
  const title = "Your system has security updates";
  await expect.element(screen.getByText(title)).toBeVisible();
  await expect.element(screen.getByText("Install them to keep browsing safely.")).toBeVisible();
  expect(screen.container.textContent).not.toContain("Rich Browser updated");
  expect(screen.container.textContent).not.toContain("review");

  await screen.getByRole("button", { name: "Dismiss" }).click();
  await expect
    .poll(() => native.settingSet.mock.calls)
    .toContainEqual(["notice.security-dismissed", "1.0.1"]);
  expect(updateNotices.current().card).toBeNull();
});

test("WebView2 is named, with no action Rich Browser cannot take", async () => {
  await start({ "notice.seen-version": "1.0.1" }, [
    { kind: "update_recommended", update_target: "browser_runtime" },
  ]);
  const screen = await render(UpdateCards);
  await expect.element(screen.getByText("WebView2 needs an update")).toBeVisible();
  expect(screen.container.querySelectorAll(".action")).toHaveLength(0);
});

test("a dismissed security notice stays away at the same version", async () => {
  await start({ "notice.seen-version": "1.0.1", "notice.security-dismissed": "1.0.1" }, [
    { kind: "update_recommended", update_target: "operating_system" },
  ]);
  const screen = await render(UpdateCards);
  expect(screen.container.querySelector(".update-stack")).toBeNull();
});

test("internal review notices never reach the sidebar", async () => {
  await start({ "notice.seen-version": "1.0.1" }, [
    { kind: "review_overdue", update_target: "zephium" },
    { kind: "unreviewed_runtime", update_target: "zephium" },
  ]);
  const screen = await render(UpdateCards);
  expect(screen.container.querySelector(".update-stack")).toBeNull();
});

test("a profile only a restart can trust raises a pill that restarts Rich Browser", async () => {
  await start({ "notice.seen-version": "1.0.1" });
  emitNativeEvent("runtimeStatusChanged", {
    ...clear,
    restart_required: true,
    restart_reason: "profile",
  });
  const screen = await render(UpdateCards);
  await screen.getByRole("button", { name: "Restart Rich Browser" }).click();
  expect(native.appRelaunch).toHaveBeenCalledOnce();
  expect(native.relaunch).not.toHaveBeenCalled();
  expect(screen.getByRole("button", { name: /dismiss|close/i }).query()).toBeNull();
});
