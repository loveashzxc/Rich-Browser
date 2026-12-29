import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import DocumentPage from "../components/DocumentPage.svelte";

const host = vi.hoisted(() => ({ send: vi.fn(), display: vi.fn() }));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ localFile: host.send });
});
vi.mock("$domain/surface", () => ({ surface: { setDocument: host.display } }));

beforeEach(() => {
  host.send.mockReset().mockResolvedValue(null);
  host.display.mockReset();
});

test("a refused document offers a new picker without exposing a path", async () => {
  const screen = await render(DocumentPage, { tab: "refused" });
  await expect.element(screen.getByRole("alert")).toBeVisible();
  expect(host.send).toHaveBeenCalledWith(
    expect.objectContaining({ kind: "present", id: "refused" }),
  );
  expect(host.display).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Open local file" }).click();
  expect(host.send).toHaveBeenCalledWith({ kind: "pick" });
});

test("closing the tab hides its viewer and discards a late address", async () => {
  let finish!: (path: string) => void;
  host.send.mockReturnValueOnce(new Promise<string>((resolve) => (finish = resolve)));
  const screen = await render(DocumentPage, { tab: "retired" });
  await vi.waitFor(() => expect(host.send).toHaveBeenCalledTimes(1));
  await screen.unmount();
  expect(host.send).toHaveBeenCalledWith({ kind: "hide", id: "retired" });
  finish("D:\\private.pdf");
  await new Promise(requestAnimationFrame);
  expect(host.display).toHaveBeenCalledExactlyOnceWith("retired", "");
});

test("only the tab's address receives the path, never the document body", async () => {
  const path = "D:\\sample.html";
  host.send.mockResolvedValueOnce(path);
  const screen = await render(DocumentPage, { tab: "own" });
  await vi.waitFor(() => expect(host.display).toHaveBeenCalledWith("own", path));
  expect(screen.container.textContent).not.toContain(path);
  expect(screen.container.querySelector("iframe, object, embed")).toBeNull();
  await screen.unmount();
  expect(host.display).toHaveBeenLastCalledWith("own", "");
});

test("one presentation follows a restored document with a delayed layout", async () => {
  let bounds = new DOMRect();
  const layout = vi
    .spyOn(HTMLElement.prototype, "getBoundingClientRect")
    .mockImplementation(() => bounds);
  const path = "D:\\Тест 1.html";
  host.send.mockResolvedValue(path);
  const screen = await render(DocumentPage, { props: { tab: "first" } });
  expect(host.send).not.toHaveBeenCalled();
  bounds = new DOMRect(5, 65, 640, 380);
  window.dispatchEvent(new Event("resize"));
  window.dispatchEvent(new Event("resize"));
  await vi.waitFor(() => expect(host.display).toHaveBeenCalledWith("first", path));
  expect(host.send.mock.calls.filter(([action]) => action.kind === "present")).toHaveLength(1);
  layout.mockRestore();
  await screen.unmount();
  expect(host.display).toHaveBeenLastCalledWith("first", "");
  expect(host.send).toHaveBeenLastCalledWith({ kind: "hide", id: "first" });
});
