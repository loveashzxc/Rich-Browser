import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import TabNameDialog from "../TabNameDialog.svelte";

const mock = vi.hoisted(() => ({
  rename: vi.fn(),
  modal: vi.fn(async (_open: boolean) => {}),
  tabs: vi.fn(),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ chromeModal: mock.modal });
});
vi.mock("$domain/tabs", () => ({ tabs: { tabs: mock.tabs, renameTab: mock.rename } }));

afterEach(() => {
  mock.rename.mockReset();
  mock.tabs.mockReset();
  mock.modal.mockClear();
});

test("changes only the chosen tab, and only after submit", async () => {
  mock.tabs.mockReturnValue([
    { id: "another", title: "Not me", url: "https://another.example/" },
    { id: "chosen", title: "Real Page", url: "https://example.test/" },
  ]);
  mock.rename.mockResolvedValue({ outcome: "applied" });
  const ondismiss = vi.fn();
  await render(TabNameDialog, { id: "chosen", ondismiss });
  const dialog = page.getByRole("dialog", { name: "Rename Tab" });
  await expect.element(dialog.getByRole("textbox")).toHaveValue("Real Page");
  await dialog.getByRole("textbox").fill("My tab");
  expect(mock.rename).not.toHaveBeenCalled();
  await dialog.getByRole("button", { name: "Save" }).click();
  expect(mock.rename).toHaveBeenCalledExactlyOnceWith("chosen", "My tab");
  await expect.poll(() => ondismiss.mock.calls.length).toBe(1);
});

test("reset clears the overlay name and a refusal leaves the editor open", async () => {
  mock.tabs.mockReturnValue([
    { id: "chosen", title: "Real Page", custom_title: "My tab", url: "https://example.test/" },
  ]);
  mock.rename.mockResolvedValue({ outcome: "rejected" });
  const ondismiss = vi.fn();
  await render(TabNameDialog, { id: "chosen", ondismiss });
  const dialog = page.getByRole("dialog", { name: "Rename Tab" });
  await expect.element(dialog.getByRole("textbox")).toHaveValue("My tab");
  await dialog.getByRole("button", { name: "Reset" }).click();
  expect(mock.rename).toHaveBeenCalledExactlyOnceWith("chosen", null);
  await expect
    .element(dialog.getByText("This change could not be verified. Try again."))
    .toBeVisible();
  expect(ondismiss).not.toHaveBeenCalled();
});
