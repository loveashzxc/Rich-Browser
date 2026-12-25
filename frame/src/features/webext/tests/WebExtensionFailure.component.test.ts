import { expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import WebExtensionFailure from "../components/WebExtensionFailure.svelte";

const store = vi.hoisted(() => ({
  dismissError: vi.fn(),
  modal: vi.fn(async (_open: boolean) => {}),
}));

vi.mock("$domain/webext", () => ({
  webext: { error: () => "No connection.", dismissError: store.dismissError },
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    surfaceRimSet: async () => {},
    panelOverlaySet: async () => {},
    chromeModal: store.modal,
  });
});

test("a failure is shown in a dialog over the page and can be closed", async () => {
  await render(WebExtensionFailure);
  await expect.element(page.getByRole("alert")).toHaveTextContent("No connection.");
  await expect.poll(() => store.modal.mock.lastCall?.[0]).toBe(true);
  await page.getByRole("button", { name: "Close", exact: true }).click();
  expect(store.dismissError).toHaveBeenCalledOnce();
});
