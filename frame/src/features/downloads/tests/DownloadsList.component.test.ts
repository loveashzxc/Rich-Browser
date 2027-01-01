import { afterEach, expect, test, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import type {
  DownloadCall,
  DownloadError,
  DownloadResponse,
  DownloadView,
} from "$shared/ipc/bindings";
import * as rowMenu from "$session/row-menu.svelte";
import "$styles/global.css";
import { applyLanguage } from "$shared/lib/locale.svelte";
import DownloadsList from "../components/DownloadsList.svelte";

const native = vi.hoisted(() => ({
  call: vi.fn(),
  listener: null as null | ((event: { payload: { profile: string } }) => void),
}));

test("resuming after a pause starts a fresh time-left estimate", async () => {
  const profile = "00000000000000000000000009";
  let time = 0;
  vi.spyOn(performance, "now").mockImplementation(() => time);
  let entry: DownloadView = {
    id: "00000000000000000000000008",
    revision: "00000001",
    created_at: "1",
    filename: "resume.zip",
    file_kind: "file",
    source: "https://example.com/",
    state: "receiving",
    received: "0",
    total: "10000",
    error: null,
    insecure: false,
    can_toggle_transfer: true,
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => ({
    kind: call.kind === "list" ? "page" : "updates",
    entries: [entry],
    next: null,
    removed: [],
    supported: true,
    cleanup: { running: false, error: null },
  }));
  const screen = await render(DownloadsList, { profile });
  await expect.poll(() => screen.container.textContent).toContain("0 B of");
  time = 1000;
  entry = { ...entry, revision: "00000002", received: "1000" };
  native.listener?.({ payload: { profile } });
  await expect.poll(() => screen.container.textContent).toContain("9 sec left");
  entry = { ...entry, revision: "00000003", state: "paused" };
  native.listener?.({ payload: { profile } });
  await expect.poll(() => screen.container.textContent).not.toContain("left");
  time = 601_000;
  entry = { ...entry, revision: "00000004", state: "receiving" };
  native.listener?.({ payload: { profile } });
  await expect.poll(() => screen.container.textContent).toContain("1,000 B of");
  expect(screen.container.textContent).not.toContain("left");
  time = 602_000;
  entry = { ...entry, revision: "00000005", received: "2000" };
  native.listener?.({ payload: { profile } });
  await expect.poll(() => screen.container.textContent).toContain("8 sec left");
  time = 603_000;
  entry = { ...entry, revision: "00000006", received: "10000" };
  native.listener?.({ payload: { profile } });
  await expect.element(screen.getByText("9.8 KB of 9.8 KB", { exact: true })).toBeVisible();
  await screen.getByRole("button", { name: "Actions", exact: true }).click();
  await expect.element(screen.getByRole("menuitem", { name: "Cancel", exact: true })).toBeVisible();
  await screen.unmount();
});
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ downloadCall: native.call });
});
vi.mock("$shared/ipc/native-events", () => ({
  events: {
    downloadsChanged: {
      listen: (listener: typeof native.listener) => {
        native.listener = listener;
        return Promise.resolve(() => {
          native.listener = null;
        });
      },
    },
  },
}));

test("retrying a live error while loading more reconciles the loaded history", async () => {
  const profile = "00000000000000000000000001";
  const cleanup = { running: false, error: null };
  const history: DownloadView = {
    id: "00000000000000000000000002",
    revision: "00000001",
    created_at: "1",
    filename: "older.zip",
    file_kind: "file",
    source: "https://example.com",
    source_is_context: false,
    state: "completed",
    received: "100",
    total: "100",
    error: null,
    insecure: false,
    can_toggle_transfer: true,
  };
  const latest = { ...history, id: "00000000000000000000000003", filename: "latest.zip" };
  const olderPage: DownloadResponse = {
    kind: "page",
    entries: [history],
    next: null,
    supported: true,
    cleanup,
  };
  let finishPage!: (response: DownloadResponse) => void;
  const loadingPage = new Promise<DownloadResponse>((resolve) => {
    finishPage = resolve;
  });
  let firstOlderPage = true;
  let failUpdates = true;
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list") {
      if (!call.before)
        return { kind: "page", entries: [latest], next: latest.id, supported: true, cleanup };
      if (!firstOlderPage) return olderPage;
      firstOlderPage = false;
      return loadingPage;
    }
    if (failUpdates) throw new Error("native call failed");
    return { kind: "updates", entries: [], removed: [], cleanup };
  });
  const screen = await render(DownloadsList, { profile });
  await screen.getByRole("button", { name: "Load more", exact: true }).click();

  native.listener?.({ payload: { profile } });
  await expect
    .element(screen.getByRole("alert"))
    .toHaveTextContent("Downloads are temporarily unavailable.");
  failUpdates = false;
  await screen.getByRole("button", { name: "Try again", exact: true }).click();
  finishPage(olderPage);

  await expect.element(screen.getByRole("alert")).not.toBeInTheDocument();
  expect(native.call).toHaveBeenLastCalledWith(profile, { kind: "updates" });
  await expect.element(screen.getByText(history.filename, { exact: true })).toBeVisible();
  await screen.unmount();
});

test("native completion replaces cancellation with ID-scoped open and reveal actions", async () => {
  const profile = "00000000000000000000000001";
  let entry: DownloadView = {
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
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [entry],
        next: null,
        supported: true,
      };
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [entry],
        removed: [],
      };
    return { kind: "applied" };
  });
  const screen = await render(DownloadsList, { profile });
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await expect.element(page.getByRole("menuitem", { name: "Cancel", exact: true })).toBeVisible();
  await expect.element(page.getByText("10 B of 100 B", { exact: true })).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Open fixture.txt", exact: true }))
    .not.toBeInTheDocument();
  entry = { ...entry, revision: "00000002", state: "cancelling" };
  native.listener?.({ payload: { profile } });
  await expect.element(page.getByText("Cancelling… · example.com", { exact: true })).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Cancel", exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Remove from list", exact: true }))
    .not.toBeInTheDocument();
  entry = { ...entry, revision: "00000003", state: "completed", received: "100" };
  native.listener?.({ payload: { profile } });
  const open = page.getByRole("button", { name: "Open fixture.txt", exact: true });
  await expect.element(open).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Show in folder", exact: true }))
    .toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Cancel", exact: true }))
    .not.toBeInTheDocument();
  await open.click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "open", id: entry.id });
  await screen.unmount();
  expect(native.listener).toBeNull();
});

test("a folder the system refused says so once and offers another folder", async () => {
  const profile = "00000000000000000000000001";
  const entry: DownloadView = {
    id: "00000000000000000000000003",
    revision: "00000004",
    created_at: "1",
    filename: "Terax_0.8.6_aarch64.dmg",
    file_kind: "file",
    source: "https://terax.app",
    source_is_context: false,
    state: "failed",
    received: "0",
    total: null,
    error: "permission",
    insecure: false,
    can_toggle_transfer: true,
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [entry],
        next: null,
        supported: true,
      };
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [],
        removed: [],
      };
    return { kind: "applied" };
  });
  const screen = await render(DownloadsList, { profile });
  const list = () => screen.container.querySelector(".downloads-list")!;
  // The panel around it stays unseen until the first read has answered.
  expect(list().hasAttribute("data-settling")).toBe(true);
  await expect.element(page.getByText("No access to this folder", { exact: true })).toBeVisible();
  await expect.poll(() => list().hasAttribute("data-settling")).toBe(false);
  await page.getByRole("button", { name: "Change Folder", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "choose_directory" });
  await page.getByRole("button", { name: "Clear finished downloads", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "clear" });
  await screen.unmount();
});

test.each<[DownloadError, string]>([
  ["file_busy", "The destination is busy"],
  ["authentication", "The website denied access"],
  ["certificate", "The secure connection could not be verified"],
  ["server", "The website could not provide the file"],
  ["runtime", "The browser process stopped"],
  ["source", "The download source could not be read"],
])(
  "%s failures retain their cause instead of claiming a lost connection",
  async (error, reason) => {
    const entry: DownloadView = {
      id: "00000000000000000000000004",
      revision: "00000001",
      created_at: "1",
      filename: "fixture.txt",
      file_kind: "file",
      source: "https://example.com",
      source_is_context: false,
      state: "failed",
      received: "10",
      total: "100",
      error,
      insecure: false,
      can_toggle_transfer: true,
    };
    native.call.mockImplementation(async (_profile: string, call: DownloadCall) =>
      call.kind === "list"
        ? {
            kind: "page",
            cleanup: { running: false, error: null },
            entries: [entry],
            next: null,
            supported: true,
          }
        : {
            kind: "updates",
            cleanup: { running: false, error: null },
            entries: [entry],
            removed: [],
          },
    );
    const screen = await render(DownloadsList, { profile: "00000000000000000000000001" });
    await expect.element(page.getByText(reason, { exact: true })).toBeVisible();
    await expect
      .element(page.getByText("The connection was lost", { exact: true }))
      .not.toBeInTheDocument();
    await expect
      .element(page.getByRole("button", { name: "Retry Download", exact: true }))
      .not.toBeInTheDocument();
    await screen.unmount();
  },
);

test("retry resumes a retained interrupted transfer by ID and keeps cancellation available", async () => {
  const profile = "00000000000000000000000001";
  let entry: DownloadView = {
    id: "00000000000000000000000005",
    revision: "00000001",
    created_at: "1",
    filename: "fixture.txt",
    file_kind: "file",
    source: "https://example.com",
    source_is_context: false,
    state: "paused",
    received: "10",
    total: "100",
    error: "connection_lost",
    insecure: false,
    can_toggle_transfer: true,
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "resume") {
      entry = { ...entry, revision: "00000002", state: "receiving", error: null };
      return { kind: "accepted" };
    }
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [entry],
        next: null,
        supported: true,
      };
    return {
      kind: "updates",
      cleanup: { running: false, error: null },
      entries: [entry],
      removed: [],
    };
  });
  const screen = await render(DownloadsList, { profile });
  await expect.element(page.getByText("The connection was lost", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await expect.element(page.getByRole("menuitem", { name: "Cancel", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await expect
    .element(page.getByRole("button", { name: "Remove from list", exact: true }))
    .not.toBeInTheDocument();
  await page.getByRole("button", { name: "Retry Download", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "resume", id: entry.id });
  await expect.element(page.getByText("10 B of 100 B", { exact: true })).toBeVisible();
  await expect
    .element(page.getByRole("button", { name: "Retry Download", exact: true }))
    .not.toBeInTheDocument();
  await screen.unmount();
});

test("a resumable short response explains retry without presenting a finished corrupt file", async () => {
  const entry: DownloadView = {
    id: "00000000000000000000000006",
    revision: "00000001",
    created_at: "1",
    filename: "fixture.txt",
    file_kind: "file",
    source: "https://example.com",
    source_is_context: false,
    state: "paused",
    received: "10",
    total: "100",
    error: "integrity",
    insecure: false,
    can_toggle_transfer: true,
  };
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) =>
    call.kind === "list"
      ? {
          kind: "page",
          cleanup: { running: false, error: null },
          entries: [entry],
          next: null,
          supported: true,
        }
      : {
          kind: "updates",
          cleanup: { running: false, error: null },
          entries: [entry],
          removed: [],
        },
  );
  const screen = await render(DownloadsList, { profile: "00000000000000000000000001" });
  await expect.element(page.getByText("The response ended early", { exact: true })).toBeVisible();
  await expect
    .element(page.getByText("The file was incomplete", { exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Retry Download", exact: true }))
    .toBeVisible();
  await expect
    .element(page.getByText("The response ended early", { exact: true }))
    .toHaveAttribute(
      "title",
      "Retry Download can resume this interrupted transfer for up to five minutes while its tab stays open.",
    );
  await screen.unmount();
});

function serving(initial: DownloadView, onCall: (call: DownloadCall) => DownloadView | null) {
  let entry = initial;
  native.call.mockClear();
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [entry],
        next: null,
        supported: true,
      };
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [entry],
        removed: [],
      };
    const next = onCall(call);
    if (next) entry = next;
    return { kind: "accepted" };
  });
}

const base: DownloadView = {
  id: "00000000000000000000000007",
  revision: "00000001",
  created_at: "1",
  filename: "setup.exe",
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

test("a revoked transfer still permits cancellation but cannot be paused", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, can_toggle_transfer: false }, () => null);
  const screen = await render(DownloadsList, { profile });
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await expect.element(page.getByRole("menuitem", { name: "Pause" })).not.toBeInTheDocument();
  await expect.element(page.getByRole("button", { name: "Pause" })).not.toBeInTheDocument();
  await expect.element(page.getByRole("menuitem", { name: "Cancel" })).toBeVisible();
  await screen.unmount();
});

test("a receiving download can be paused and then resumed, and a pause is not shown as a problem", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, filename: "movie.mp4" }, (call) =>
    call.kind === "pause"
      ? { ...base, filename: "movie.mp4", revision: "00000002", state: "paused" }
      : call.kind === "resume"
        ? { ...base, filename: "movie.mp4", revision: "00000003" }
        : null,
  );
  const screen = await render(DownloadsList, { profile });

  await page.getByRole("button", { name: "Pause", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "pause", id: base.id });
  await expect.element(page.getByText("Paused", { exact: true })).toBeVisible();
  // Nobody interrupted it, so it does not offer a retry or read as an error.
  await expect
    .element(page.getByRole("button", { name: "Retry Download", exact: true }))
    .not.toBeInTheDocument();
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await expect.element(page.getByRole("menuitem", { name: "Cancel", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Actions", exact: true }).click();

  await page.getByRole("button", { name: "Resume", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "resume", id: base.id });
  await expect.element(page.getByRole("button", { name: "Pause", exact: true })).toBeVisible();
  await screen.unmount();
});

test("a download of a risky type asks before it is kept and can be deleted instead", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, revision: "00000002", state: "held", received: "100" }, (call) =>
    call.kind === "keep"
      ? { ...base, revision: "00000003", state: "completed", received: "100" }
      : call.kind === "discard"
        ? { ...base, revision: "00000003", state: "cancelled" }
        : null,
  );
  const screen = await render(DownloadsList, { profile });

  await expect
    .element(
      page.getByText("This file type may be dangerous. Keep it only if you trust the source."),
    )
    .toBeVisible();
  // The warning is shown in full on its own wrapped lines, never cut to
  // one truncated line, and the choice sits on the line under the text.
  const heldLine = document.querySelector('li[data-state="held"] .line');
  expect(heldLine).not.toBeNull();
  const heldStyle = getComputedStyle(heldLine as Element);
  expect(heldStyle.whiteSpace).toBe("normal");
  expect(heldStyle.textOverflow).toBe("clip");
  const heldActions = document.querySelector('li[data-state="held"] .held-actions');
  const heldBody = document.querySelector('li[data-state="held"] .body');
  expect(heldActions).not.toBeNull();
  expect(heldBody).not.toBeNull();
  const actionsRect = (heldActions as Element).getBoundingClientRect();
  const bodyRect = (heldBody as Element).getBoundingClientRect();
  expect(actionsRect.top).toBeGreaterThanOrEqual(bodyRect.bottom - 1);
  // Held is not finished: it cannot be opened or forgotten before a decision.
  await expect
    .element(page.getByRole("button", { name: "Open setup.exe", exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Remove from list", exact: true }))
    .not.toBeInTheDocument();

  await page.getByRole("button", { name: "Keep anyway", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "keep", id: base.id });
  await expect
    .element(page.getByRole("button", { name: "Open setup.exe", exact: true }))
    .toBeVisible();
  await screen.unmount();
});

test("a pending download names what it waits on, and its menu can cancel it", async () => {
  const profile = "00000000000000000000000001";
  serving(
    { ...base, revision: "00000002", state: "pending", waiting: "site_permission" },
    (call) =>
      call.kind === "cancel" ? { ...base, revision: "00000003", state: "cancelled" } : null,
  );
  const screen = await render(DownloadsList, { profile });
  await expect
    .element(page.getByText("Waiting for your permission to download", { exact: true }))
    .toBeVisible();
  await expect.element(page.getByText("Waiting to save", { exact: true })).not.toBeInTheDocument();
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await page.getByRole("menuitem", { name: "Cancel", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "cancel", id: base.id });
  await screen.unmount();
});

test("a pending download waiting on the destination picker says so", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, revision: "00000002", state: "pending", waiting: "destination" }, () => null);
  const screen = await render(DownloadsList, { profile });
  await expect
    .element(page.getByText("Waiting to choose where to save it", { exact: true }))
    .toBeVisible();
  await screen.unmount();
});

test("a completed download's actions copy the verified path and forget separately", async () => {
  const profile = "00000000000000000000000001";
  const completed = { ...base, state: "completed" as const, received: "100" };
  const writeText = vi.fn(async (_text: string) => {});
  Object.defineProperty(navigator, "clipboard", { value: { writeText }, configurable: true });
  native.call.mockClear();
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => {
    if (call.kind === "list")
      return {
        kind: "page",
        cleanup: { running: false, error: null },
        entries: [completed],
        next: null,
        supported: true,
      };
    if (call.kind === "updates")
      return {
        kind: "updates",
        cleanup: { running: false, error: null },
        entries: [completed],
        removed: [],
      };
    if (call.kind === "copy_path") return { kind: "path", path: "D:\\Downloads\\setup.exe" };
    return { kind: "applied" };
  });
  const screen = await render(DownloadsList, { profile });
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  for (const name of ["Open File", "Show in folder", "Copy path", "Remove from list"])
    await expect.element(page.getByRole("menuitem", { name, exact: true })).toBeVisible();
  const erase = page.getByRole("menuitem", { name: "Delete file from disk…", exact: true });
  await expect.element(erase).toBeVisible();

  await page.getByRole("menuitem", { name: "Copy path", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "copy_path", id: base.id });
  await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith("D:\\Downloads\\setup.exe"));
  expect(native.call).not.toHaveBeenCalledWith(profile, { kind: "forget", id: base.id });
  expect(native.call).not.toHaveBeenCalledWith(profile, { kind: "delete_file", id: base.id });
  await screen.unmount();
});

test("a right click offers the same actions as the row's button", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, state: "completed", received: "100" }, () => null);
  const screen = await render(DownloadsList, { profile });
  const button = page.getByRole("button", { name: "Actions", exact: true });
  await button.click();
  const listed = page
    .getByRole("menuitem")
    .elements()
    .map((element) => element.textContent?.trim());
  await button.click();
  screen.container
    .querySelector("li")!
    .dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, button: 2 }));
  const menu = rowMenu.current()!;
  expect(menu.entries.flatMap((entry) => (entry.kind === "item" ? [entry.label] : []))).toEqual(
    listed,
  );
  menu.onselect("reveal");
  await vi.waitFor(() =>
    expect(native.call).toHaveBeenCalledWith(profile, { kind: "reveal", id: base.id }),
  );
  menu.onselect("delete");
  await expect.element(page.getByRole("button", { name: "Cancel", exact: true })).toHaveFocus();
  expect(native.call).not.toHaveBeenCalledWith(profile, { kind: "delete_file", id: base.id });
  rowMenu.close();
  await screen.unmount();
});

test("deleting the file from disk asks first, and forgetting stays a separate act", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, state: "completed", received: "100" }, (call) =>
    call.kind === "delete_file"
      ? { ...base, revision: "00000002", state: "deleted" as const, received: "100" }
      : call.kind === "forget"
        ? null
        : null,
  );
  const screen = await render(DownloadsList, { profile });
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await page.getByRole("menuitem", { name: "Delete file from disk…", exact: true }).click();
  await expect
    .element(page.getByText("Delete setup.exe from disk?", { exact: true }))
    .toBeVisible();
  // Backing out deletes nothing and focuses the safe choice first.
  await expect.poll(() => document.activeElement?.textContent?.trim()).toBe("Cancel");
  await page.getByRole("button", { name: "Cancel", exact: true }).click();
  expect(native.call).not.toHaveBeenCalledWith(profile, { kind: "delete_file", id: base.id });

  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await page.getByRole("menuitem", { name: "Delete file from disk…", exact: true }).click();
  await page.getByRole("button", { name: "Delete file from disk…", exact: true }).click();
  expect(native.call).toHaveBeenCalledWith(profile, { kind: "delete_file", id: base.id });
  expect(native.call).not.toHaveBeenCalledWith(profile, { kind: "forget", id: base.id });
  await expect.element(page.getByText(/File deleted/u)).toBeVisible();

  // The deleted row offers only forgetting the entry.
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await expect
    .element(page.getByRole("menuitem", { name: "Remove from list", exact: true }))
    .toBeVisible();
  await expect
    .element(page.getByRole("menuitem", { name: "Delete file from disk…", exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("menuitem", { name: "Open", exact: true }))
    .not.toBeInTheDocument();
  await screen.unmount();
});

test("a terminal failure cannot be replayed, so its menu offers only forgetting", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, state: "failed", error: "network" }, () => null);
  const screen = await render(DownloadsList, { profile });
  await page.getByRole("button", { name: "Actions", exact: true }).click();
  await expect
    .element(page.getByRole("menuitem", { name: "Remove from list", exact: true }))
    .toBeVisible();
  await expect
    .element(page.getByRole("menuitem", { name: "Retry Download", exact: true }))
    .not.toBeInTheDocument();
  await expect
    .element(page.getByRole("button", { name: "Retry Download", exact: true }))
    .not.toBeInTheDocument();
  await screen.unmount();
});

test("deleting a held download sends the discard and no keep", async () => {
  const profile = "00000000000000000000000001";
  serving({ ...base, revision: "00000002", state: "held", received: "100" }, (call) =>
    call.kind === "discard" ? { ...base, revision: "00000003", state: "cancelled" } : null,
  );
  const screen = await render(DownloadsList, { profile });

  await page.getByRole("button", { name: "Delete", exact: true }).click();

  expect(native.call).toHaveBeenCalledWith(profile, { kind: "discard", id: base.id });
  expect(native.call).not.toHaveBeenCalledWith(profile, { kind: "keep", id: base.id });
  await expect.element(page.getByText("Cancelled · example.com")).toBeVisible();
  await screen.unmount();
});

test("search and kinds are asked of native history, and the cross only forgets", async () => {
  const profile = "0000000000000000000000000f";
  const done: DownloadView = {
    id: "00000000000000000000000002",
    revision: "00000001",
    created_at: "1",
    filename: "older.zip",
    file_kind: "archive",
    source: "https://example.com",
    state: "completed",
    received: "100",
    total: "100",
    error: null,
    insecure: false,
  };
  native.call.mockReset();
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) =>
    call.kind === "list"
      ? {
          kind: "page",
          entries: call.filter?.text === "nothing" ? [] : [done],
          next: null,
          supported: true,
          cleanup: { running: false, error: null },
        }
      : call.kind === "updates"
        ? { kind: "updates", entries: [], removed: [], cleanup: { running: false, error: null } }
        : { kind: "accepted" },
  );
  const screen = await render(DownloadsList, { profile });
  await screen.getByRole("radio", { name: "Archives" }).click();
  await expect
    .poll(() => native.call.mock.calls.at(-1)?.[1])
    .toEqual({ kind: "list", before: null, limit: 50, filter: { text: "", group: "archives" } });
  await screen.getByRole("searchbox", { name: "Find a file" }).fill("nothing");
  await expect.element(screen.getByText("Nothing found.")).toBeVisible();
  await screen.getByRole("searchbox", { name: "Find a file" }).fill("");
  await screen.getByRole("button", { name: "Remove from list: older.zip" }).click();
  await expect.poll(() => native.call.mock.calls.map(([, call]) => call.kind)).toContain("forget");
  expect(native.call.mock.calls.map(([, call]) => call.kind)).not.toContain("delete_file");
  await screen.unmount();
});

test("a stopped download offers a retry only while its address is still known", async () => {
  const profile = "00000000000000000000000021";
  const entry = (
    id: string,
    can_retry: boolean,
    error: DownloadError = "network",
  ): DownloadView => ({
    id,
    revision: "00000001",
    created_at: "1",
    filename: `${can_retry ? "kept" : "old"}.zip`,
    file_kind: "file",
    source: "https://example.com/",
    state: "interrupted",
    received: "1",
    total: "10",
    error,
    insecure: false,
    can_retry,
  });
  const entries = [
    entry("00000000000000000000000022", true),
    entry("00000000000000000000000023", false),
    // Fetching a blocked download again would be refused again.
    entry("00000000000000000000000024", false, "blocked"),
  ];
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) =>
    call.kind === "list" || call.kind === "updates"
      ? {
          kind: call.kind === "list" ? "page" : "updates",
          entries,
          next: null,
          removed: [],
          supported: true,
          cleanup: { running: false, error: null },
        }
      : { kind: "applied" },
  );
  const screen = await render(DownloadsList, { profile });
  const retry = screen.getByRole("button", { name: "Retry", exact: true });
  await expect.element(retry).toBeVisible();
  expect(retry.elements()).toHaveLength(1);
  expect(screen.container.textContent).toContain("Downloads from this site are blocked");
  expect(screen.container.textContent?.match(/download it again/gi)).toHaveLength(1);
  await retry.click();
  expect(native.call).toHaveBeenCalledWith(profile, {
    kind: "retry",
    id: "00000000000000000000000022",
  });
  await screen.unmount();
});

test.each(["en", "ru"] as const)(
  "the list keeps to a panel's width, empty and with files (%s)",
  async (language) => {
    await applyLanguage(language);
    for (const entries of [
      [],
      [
        {
          id: "00000000000000000000000004",
          revision: "00000001",
          created_at: "1",
          filename: "a-very-long-file-name-that-has-to-be-cut-somewhere.zip",
          file_kind: "file",
          source: "https://example.com",
          source_is_context: false,
          state: "completed",
          received: "100",
          total: "100",
          error: null,
          insecure: false,
          can_toggle_transfer: false,
        } satisfies DownloadView,
      ],
    ]) {
      native.call.mockImplementation(async (_profile: string, call: DownloadCall) =>
        call.kind === "list"
          ? {
              kind: "page",
              cleanup: { running: false, error: null },
              entries,
              next: null,
              supported: true,
            }
          : {
              kind: "updates",
              cleanup: { running: false, error: null },
              entries: [],
              removed: [],
            },
      );
      const screen = await render(DownloadsList, { profile: "00000000000000000000000001" });
      screen.container.style.width = "332px";
      const list = screen.container.querySelector<HTMLElement>(".downloads-list")!;
      await expect.poll(() => list.hasAttribute("data-settling")).toBe(false);
      expect(list.scrollWidth).toBeLessThanOrEqual(list.clientWidth);
      for (const part of list.querySelectorAll(".tools > *, .downloads-list > *"))
        expect(part.getBoundingClientRect().right).toBeLessThanOrEqual(
          list.getBoundingClientRect().right + 0.5,
        );
      await screen.unmount();
    }
    await applyLanguage("en");
  },
);

// A failed assertion must not leave the next test in another language.
afterEach(async () => {
  await applyLanguage("en");
});

async function emptyList(width: number) {
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => ({
    kind: call.kind === "list" ? "page" : "updates",
    cleanup: { running: false, error: null },
    entries: [],
    next: null,
    removed: [],
    supported: true,
  }));
  const screen = await render(DownloadsList, { profile: "00000000000000000000000001" });
  screen.container.style.width = `${width}px`;
  const list = screen.container.querySelector<HTMLElement>(".downloads-list")!;
  await expect.poll(() => list.hasAttribute("data-settling")).toBe(false);
  const radios = () => [...list.querySelectorAll<HTMLElement>('[role="radio"]')];
  const rows = () => new Set(radios().map((radio) => radio.offsetTop)).size;
  return { screen, list, radios, rows };
}

/** How far the travelling plate is from the chosen kind, in px. */
function plateOff(list: HTMLElement) {
  const plate = list.querySelector(".thumb")?.getBoundingClientRect();
  const chosen = list.querySelector('[aria-checked="true"]')!.getBoundingClientRect();
  return plate
    ? Math.max(
        Math.abs(plate.left - chosen.left),
        Math.abs(plate.top - chosen.top),
        Math.abs(plate.width - chosen.width),
      )
    : Infinity;
}

test.each(["en", "ru", "de", "uk"] as const)(
  "all five kinds are in sight in a narrow panel, none cut short (%s)",
  async (language) => {
    await applyLanguage(language);
    const { screen, list, radios, rows } = await emptyList(300);
    expect(radios()).toHaveLength(5);
    await expect.poll(rows).toBe(2);
    // Three above two, never one kind left alone on its row.
    const above = () => radios().filter((radio) => radio.offsetTop === radios()[0]!.offsetTop);
    await expect.poll(() => above().length).toBe(3);
    const edge = list.getBoundingClientRect().right + 0.5;
    for (const radio of radios()) {
      const text = radio.querySelector<HTMLElement>(".text")!;
      expect(radio.getBoundingClientRect().right).toBeLessThanOrEqual(edge);
      expect(text.scrollWidth).toBeLessThanOrEqual(text.clientWidth);
    }
    await screen.unmount();
  },
);

test("a wide place keeps the kinds in one row of equal widths", async () => {
  const { screen, radios, rows } = await emptyList(900);
  const equal = () => new Set(radios().map((radio) => Math.round(radio.offsetWidth))).size;
  await expect.poll(rows).toBe(1);
  await expect.poll(equal).toBe(1);
  // A panel narrowed and widened again finds its way back to one equal row.
  screen.container.style.width = "300px";
  await expect.poll(rows).toBe(2);
  screen.container.style.width = "900px";
  await expect.poll(rows).toBe(1);
  await expect.poll(equal).toBe(1);
  await screen.unmount();
});

test("the arrows choose across both rows and the plate follows", async () => {
  const { screen, list, rows } = await emptyList(300);
  await expect.poll(rows).toBe(2);
  const radio = (name: string) => screen.getByRole("radio", { name });
  await radio("All").click();
  await userEvent.keyboard("{End}");
  await expect.element(radio("Archives")).toHaveAttribute("aria-checked", "true");
  await expect.element(radio("Archives")).toHaveFocus();
  await expect.poll(() => plateOff(list)).toBeLessThan(1);
  await userEvent.keyboard("{ArrowUp}");
  await expect.element(radio("Video")).toHaveAttribute("aria-checked", "true");
  await userEvent.keyboard("{ArrowRight}{ArrowRight}");
  await expect.element(radio("All")).toHaveAttribute("aria-checked", "true");
  await expect.poll(() => plateOff(list)).toBeLessThan(1);
  await screen.unmount();
});

test("an empty list says one line", async () => {
  const { screen, list } = await emptyList(332);
  await expect.element(screen.getByText("No downloads yet")).toBeVisible();
  expect(list.querySelector(".tools + *")?.textContent?.trim()).toBe("No downloads yet");
  await screen.unmount();
});

test("a failure is said whole on lines of its own, clear of the menu", async () => {
  await applyLanguage("ru");
  const entry = (id: string, filename: string, error: DownloadError): DownloadView => ({
    id: `0000000000000000000000003${id}`,
    revision: "00000001",
    created_at: String(Math.floor(Date.now() / 1000)),
    filename,
    file_kind: "file",
    source: "https://example.com/",
    state: "failed",
    received: "0",
    total: "10",
    error,
    insecure: false,
    can_toggle_transfer: false,
  });
  native.call.mockImplementation(async (_profile: string, call: DownloadCall) => ({
    kind: call.kind === "list" ? "page" : "updates",
    entries: [
      entry("1", "Таблица расходов.xlsx", "connection_lost"),
      entry("2", `${"Очень длинное имя файла ".repeat(6)}.xlsx`, "file_too_large"),
    ],
    next: null,
    removed: [],
    supported: true,
    cleanup: { running: false, error: null },
  }));
  document.body.style.cssText = "margin:0;width:336px";
  const screen = await render(DownloadsList, { profile: "00000000000000000000000030" });
  try {
    await expect.element(screen.getByText("Соединение потеряно")).toBeVisible();
    const rows = [...screen.container.querySelectorAll<HTMLElement>("li")];
    const box = (row: Element, selector: string) =>
      row.querySelector(selector)!.getBoundingClientRect();
    // Two lines, and a third for the longer reason.
    expect(rows.map((row) => Math.round(box(row, ".line").height)).toSorted()).toEqual([32, 48]);
    for (const row of rows) {
      const line = row.querySelector<HTMLElement>(".line")!;
      expect(line.scrollWidth).toBeLessThanOrEqual(line.clientWidth);
      expect(line.scrollHeight).toBeLessThanOrEqual(line.clientHeight);
      expect(
        box(row, ".icon-button[aria-haspopup]").left - box(row, ".name").right,
      ).toBeGreaterThan(11.9);
      expect(row.getBoundingClientRect().right).toBeLessThanOrEqual(336);
    }
    await screen.getByRole("button", { name: "Действия" }).last().click();
    await expect.element(screen.getByRole("menu")).toBeVisible();
    expect(box(screen.container, ".ui-search").height).toBe(35);
  } finally {
    document.body.style.cssText = "";
    await screen.unmount();
    await applyLanguage("en");
  }
});
