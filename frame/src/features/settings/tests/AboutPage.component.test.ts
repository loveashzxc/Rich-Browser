import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { emitNativeEvent } from "$shared/testing/native-events";
import { runtime } from "$domain/runtime";
import * as notices from "$session/notice.svelte";
import { searchSettings } from "../lib/settings-model";
import AboutPage from "../components/sections/AboutPage.svelte";

const REPORT = vi.hoisted(() => "Zephium diagnostics\nApp: Zephium 1.0.1\nLog: 2 lines");

const native = vi.hoisted(() => ({
  os: "Windows 11" as string | null,
  relaunch: vi.fn(async () => true),
  appRelaunch: vi.fn(async () => true),
  openUrl: vi.fn(async () => ({ accepted: true, operation_id: null })),
  report: vi.fn(async (): Promise<string | null> => REPORT),
  logs: vi.fn(async () => true),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    releaseUpdate: async () => null,
    aboutInfo: async () =>
      native.os === null ? null : { version: "1.0.1", os: native.os, arch: "x86_64" },
    appRelaunch: native.appRelaunch,
    browserOpenUrl: native.openUrl,
    diagnosticsReport: native.report,
    diagnosticsShowLogs: native.logs,
  });
});

vi.mock("$domain/preferences", () => ({
  preferences: {
    value: (key: string) => ({ "updates.auto-check": "true" })[key],
    workEnabled: () => true,
    enabled: () => true,
    saving: () => false,
    saveFailed: () => false,
    set: vi.fn().mockResolvedValue(undefined),
  },
}));

beforeEach(async () => {
  vi.clearAllMocks();
  native.os = "Windows 11";
  await runtime.init();
});
afterEach(() => {
  runtime.dispose();
});

test("manual distribution exposes no upstream update or account actions", async () => {
  const screen = await render(AboutPage);
  expect(screen.getByRole("button", { name: "Check now" }).query()).toBeNull();
  expect(
    screen.getByRole("switch", { name: "Check for updates automatically" }).query(),
  ).toBeNull();
  expect(searchSettings("updates automatically").map((row) => row.target)).not.toContain(
    "updates.auto-check",
  );
  expect(native.openUrl).not.toHaveBeenCalled();
});

test("the publisher is loveashzxc, the legal line is gone, and Licenses opens the notices", async () => {
  const screen = await render(AboutPage);
  await expect.element(screen.getByText(/loveashzxc/)).toBeVisible();
  expect(screen.container.textContent).not.toMatch(/Rich(?! Browser)/u);
  expect(screen.container.textContent).not.toContain("EasyList CC BY-SA 3.0 · uAssets");
  expect(screen.container.querySelector("small")).toBeNull();
  expect(screen.container.querySelector("#about-licenses")).toBeNull();
  await screen.getByRole("button", { name: "Licenses" }).click();
  const list = screen.container.querySelector("#about-licenses")!;
  for (const text of ["Zephium", "MPL 2.0", "EasyList", "CC BY-SA 3.0", "uAssets", "GPL-3.0"]) {
    expect(list.textContent).toContain(text);
  }
  await screen.getByRole("button", { name: "Project source code" }).click();
  expect(native.openUrl).toHaveBeenCalledWith("https://github.com/loveashzxc/Rich-Browser", true);
  expect(screen.getByRole("button", { name: "Full license texts" }).elements()).toHaveLength(3);
});

test("a system behind on security updates is explained where the rail sends people", async () => {
  emitNativeEvent("runtimeStatusChanged", {
    restart_required: false,
    restart_reason: null,
    session_set_aside: false,
    user_content_degraded_scope_count: 0,
    security_advisories: [
      { kind: "review_overdue", update_target: "zephium" },
      { kind: "update_recommended", update_target: "operating_system" },
    ],
  });
  const screen = await render(AboutPage);
  await expect.element(screen.getByText("Install them to keep browsing safely.")).toBeVisible();
  expect(screen.container.textContent).not.toContain("review");
});

/** What the clipboard does: the item's text is awaited, and a failure there rejects the write. */
async function acceptingWrite(items: ClipboardItems) {
  await items[0]?.getType("text/plain");
}

test("one click copies the diagnostics, and the preview shows the same text", async () => {
  notices.dismiss(notices.notice()?.id ?? 0);
  const write = vi.spyOn(navigator.clipboard, "write").mockImplementation(acceptingWrite);
  const screen = await render(AboutPage);

  await screen.getByRole("button", { name: "Show What Is Copied" }).click();
  await expect
    .element(screen.getByRole("textbox", { name: "Diagnostic information" }))
    .toHaveValue(REPORT);

  await screen.getByRole("button", { name: "Copy Diagnostics" }).click();
  await vi.waitFor(() => expect(write).toHaveBeenCalledOnce());
  const item = write.mock.calls[0]?.[0][0];
  expect(await (await item?.getType("text/plain"))?.text()).toBe(REPORT);
  await vi.waitFor(() =>
    expect(notices.notice()?.text).toBe("Copied. Paste it into your GitHub issue."),
  );
  expect(native.report).toHaveBeenCalledTimes(2);

  await screen.getByRole("button", { name: "Hide" }).click();
  expect(screen.getByRole("textbox", { name: "Diagnostic information" }).query()).toBeNull();
});

test("a clipboard that refuses the rich write is tried again as text", async () => {
  notices.dismiss(notices.notice()?.id ?? 0);
  vi.spyOn(navigator.clipboard, "write").mockRejectedValue(
    new DOMException("no", "NotAllowedError"),
  );
  const writeText = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  const screen = await render(AboutPage);
  await screen.getByRole("button", { name: "Copy Diagnostics" }).click();
  await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith(REPORT));
  await vi.waitFor(() => expect(notices.notice()?.text).toContain("Copied."));
});

test("a clipboard that refuses everything leaves the text to copy by hand", async () => {
  notices.dismiss(notices.notice()?.id ?? 0);
  vi.spyOn(navigator.clipboard, "write").mockRejectedValue(
    new DOMException("no", "NotAllowedError"),
  );
  vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(
    new DOMException("no", "NotAllowedError"),
  );
  const screen = await render(AboutPage);
  await screen.getByRole("button", { name: "Copy Diagnostics" }).click();
  await expect
    .element(screen.getByText("Couldn’t copy. Select the text below and copy it yourself."))
    .toBeVisible();
  await expect
    .element(screen.getByRole("textbox", { name: "Diagnostic information" }))
    .toHaveValue(REPORT);
  expect(notices.notice()).toBeNull();
});

test("diagnostics that cannot be read say so and can be tried again", async () => {
  notices.dismiss(notices.notice()?.id ?? 0);
  native.report.mockResolvedValueOnce(null);
  vi.spyOn(navigator.clipboard, "write").mockImplementation(acceptingWrite);
  const screen = await render(AboutPage);
  await screen.getByRole("button", { name: "Copy Diagnostics" }).click();
  await expect.element(screen.getByText("Couldn’t read the diagnostics. Try again.")).toBeVisible();
  expect(notices.notice()).toBeNull();
  await screen.getByRole("button", { name: "Copy Diagnostics" }).click();
  await vi.waitFor(() => expect(notices.notice()?.text).toContain("Copied."));
  expect(screen.getByText("Couldn’t read the diagnostics. Try again.").query()).toBeNull();
});

test("the log folder opens from About, and settings search finds both actions", async () => {
  const screen = await render(AboutPage);
  await screen.getByRole("button", { name: "Show Log Folder" }).click();
  expect(native.logs).toHaveBeenCalledOnce();
  expect(searchSettings("bug report").map((result) => result.target)).toContain(
    "about.diagnostics",
  );
});

test("a restart the runtime waits on is offered in About, even without updates", async () => {
  emitNativeEvent("runtimeStatusChanged", {
    restart_required: true,
    restart_reason: "runtime_update",
    session_set_aside: false,
    user_content_degraded_scope_count: 0,
    security_advisories: [],
  });
  const screen = await render(AboutPage);
  await expect.element(screen.getByText("Restart needed")).toBeVisible();
  await expect
    .element(screen.getByText("A newer WebView2 is installed.", { exact: false }))
    .toBeVisible();
  await screen.getByRole("button", { name: "Restart to finish updating" }).click();
  expect(native.appRelaunch).toHaveBeenCalledOnce();
  expect(native.relaunch).not.toHaveBeenCalled();
});
