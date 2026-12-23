import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type { DownloadCall } from "$shared/ipc/bindings";
import { emitNativeEvent } from "$shared/testing/native-events";
import { runtime } from "$domain/runtime";
import { updateNotices } from "$features/updates";
import UpdateLook from "./UpdateLook.svelte";

const native = vi.hoisted(() => ({
  stored: { "notice.seen-version": "1.0.0" } as Record<string, string>,
}));

const cleanup = { running: false, error: null };
const receiving = {
  id: "d1",
  revision: "1",
  created_at: "2026-10-04T10:00:00Z",
  filename: "Example.zip",
  file_kind: "archive" as const,
  source: "https://example.com",
  state: "receiving" as const,
  received: "48000000",
  total: "120000000",
  error: null,
  insecure: false,
};

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    aboutInfo: async () => ({ version: "1.0.1", os: "Windows 11", arch: "x86_64" }),
    settingGet: async (key: string) => native.stored[key] ?? null,
    settingSet: async () => ({ accepted: true, operation_id: null }),
    downloadCall: async (_profile: string, call: DownloadCall) =>
      call.kind === "updates"
        ? { kind: "updates" as const, entries: [receiving], removed: [], cleanup }
        : { kind: "page" as const, entries: [receiving], next: null, supported: true, cleanup },
    runCommand: async () => ({ accepted: true, operation_id: null }),
    toolsMenuPopup: async () => true,
  });
});

afterEach(() => {
  updateNotices.dispose();
  runtime.dispose();
});

async function start(advisory: boolean) {
  await runtime.init();
  emitNativeEvent("runtimeStatusChanged", {
    restart_required: !advisory,
    restart_reason: advisory ? null : "runtime_update",
    session_set_aside: !advisory,
    user_content_degraded_scope_count: 0,
    security_advisories: advisory
      ? [{ kind: "update_recommended", update_target: "operating_system" }]
      : [],
  });
  await updateNotices.init();
}

async function shoot(target: HTMLElement, name: string) {
  for (const theme of ["dark", "light"]) {
    document.documentElement.dataset.theme = theme;
    await page.elementLocator(target).screenshot({
      path: `../../../../../target/update-ui/${name}-${theme}.png`,
    });
  }
  document.documentElement.dataset.theme = "dark";
}

// Rendered references for the foot of the column, in both themes, beside a
// download in progress and at rail width.
test("the card and the pill sit between a download and the dock", async () => {
  await start(false);
  await page.viewport(420, 520);
  const screen = await render(UpdateLook, { props: { download: true } });
  await expect.element(screen.getByText("Example.zip")).toBeVisible();
  const stack = screen.container.querySelector<HTMLElement>(".update-stack")!;
  const card = stack.querySelector("[data-variant='card']")!;
  const pill = stack.querySelector("[data-variant='pill']")!;
  const dock = screen.container.querySelector(".dock")!;
  const download = screen.container.querySelector(".download-card")!;
  // Download, then card, then pill, then dock, none overlapping.
  const bottom = (element: Element) => element.getBoundingClientRect().bottom;
  const top = (element: Element) => element.getBoundingClientRect().top;
  expect(bottom(download)).toBeLessThanOrEqual(top(card));
  expect(bottom(card)).toBeLessThanOrEqual(top(pill));
  expect(bottom(pill)).toBeLessThanOrEqual(top(dock));
  expect(download.getBoundingClientRect().width).toBe(card.getBoundingClientRect().width);
  expect(card.getBoundingClientRect().width).toBe(pill.getBoundingClientRect().width);
  await new Promise((done) => setTimeout(done, 400));
  await shoot(screen.container, "column");
});

test("the security card at full width", async () => {
  await start(true);
  await page.viewport(420, 520);
  const screen = await render(UpdateLook);
  await expect.element(screen.getByRole("button", { name: "Dismiss" })).toBeVisible();
  await new Promise((done) => setTimeout(done, 400));
  await shoot(screen.container, "security");
});

test("one glyph at rail width", async () => {
  await start(false);
  await page.viewport(420, 520);
  const screen = await render(UpdateLook, { props: { compact: true } });
  const plate = screen.getByRole("button", { name: "Restart to finish updating" });
  await expect.element(plate).toBeVisible();
  expect(plate.element().getBoundingClientRect().width).toBe(40);
  await new Promise((done) => setTimeout(done, 400));
  await shoot(screen.container, "rail");
});
