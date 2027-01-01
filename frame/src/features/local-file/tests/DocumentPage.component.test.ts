import { beforeEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import type { LocalFileAccess } from "$shared/ipc/bindings";
import { nativeEventNames } from "$shared/ipc/native-events";
import DocumentPage from "../components/DocumentPage.svelte";

const host = vi.hoisted(() => ({
  send: vi.fn(),
  access: vi.fn(),
  display: vi.fn(),
  hold: vi.fn(() => () => {}),
}));

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({ localFile: host.send, localFileAccess: host.access });
});
vi.mock("$domain/surface", () => ({
  surface: { setDocument: host.display },
  holdChromeModal: host.hold,
}));

beforeEach(() => {
  host.send.mockReset().mockResolvedValue(null);
  host.access.mockReset().mockResolvedValue(null);
  host.display.mockReset();
});

const page = (set: Partial<LocalFileAccess> = {}): LocalFileAccess => ({
  folder: "Сайт",
  scope: "folder",
  granted: false,
  wanted: [],
  missed: [],
  more: false,
  link: null,
  ...set,
});
const settled = () => new Promise((resolve) => setTimeout(resolve, 520));
const changed = (id: string, reopen = false) =>
  window.dispatchEvent(
    new CustomEvent(nativeEventNames.localFileChanged, { detail: { id, reopen } }),
  );
const presented = () => host.send.mock.calls.filter(([action]) => action.kind === "present").length;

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

test("the strip opens the page again only after the person agrees", async () => {
  host.send.mockResolvedValue("D:\\site.html");
  host.access.mockResolvedValue(page({ wanted: ["look.css", "a\\b.png"] }));
  const screen = await render(DocumentPage, { tab: "site" });
  const allow = screen.getByRole("button", { name: "Allow" });
  await expect.element(allow).toBeVisible();
  const list = screen.getByRole("list");
  await expect.element(list).not.toBeInTheDocument();
  await screen.getByRole("button", { name: "Files: 2" }).click();
  await expect.element(list).toHaveTextContent("look.css");
  await settled();
  host.access.mockResolvedValue(page({ granted: true }));
  await allow.click();
  expect(host.access).toHaveBeenCalledWith({ kind: "allow", id: "site" });
  await vi.waitFor(() => expect(presented()).toBe(2));
  await expect.element(allow).not.toBeInTheDocument();
});

test("a shared folder shows its list, and a list that just changed is not agreed to", async () => {
  host.send.mockResolvedValue("D:\\site.html");
  host.access.mockResolvedValue(page({ scope: "listed", wanted: ["a.css"] }));
  const screen = await render(DocumentPage, { tab: "shared" });
  await expect.element(screen.getByRole("list")).toHaveTextContent("a.css");
  await settled();
  host.access.mockResolvedValue(page({ scope: "listed", wanted: ["a.css", "passport.png"] }));
  changed("shared");
  await expect.element(screen.getByText("passport.png")).toBeVisible();
  const allow = screen.getByRole("button", { name: "Allow" });
  (allow.element() as HTMLElement).click();
  expect(host.access).not.toHaveBeenCalledWith({ kind: "allow", id: "shared" });
  await settled();
  await allow.click();
  expect(host.access).toHaveBeenCalledWith({ kind: "allow", id: "shared" });
});

test("a place with other people's files offers nothing to allow", async () => {
  host.send.mockResolvedValue("C:\\site.html");
  host.access.mockResolvedValue(page({ scope: "never", wanted: ["a.css"] }));
  const screen = await render(DocumentPage, { tab: "home" });
  await expect.element(screen.getByText(/a folder of their own/)).toBeVisible();
  await expect.element(screen.getByRole("button", { name: "Allow" })).not.toBeInTheDocument();
});

test("what did not load is named with its reason; the internet alone is not", async () => {
  host.send.mockResolvedValue("D:\\site.html");
  const net = { name: "https://cdn.example/a.js", reason: "internet" as const };
  host.access.mockResolvedValue(page({ missed: [net] }));
  const screen = await render(DocumentPage, { tab: "miss" });
  await vi.waitFor(() => expect(host.access).toHaveBeenCalled());
  await expect.element(screen.getByText(/^Not loaded/)).not.toBeInTheDocument();
  host.access.mockResolvedValue(
    page({ granted: true, missed: [net, { name: "data.json", reason: "kind" }] }),
  );
  changed("other");
  changed("miss");
  await screen.getByRole("button", { name: "Files: 2" }).click();
  await expect.element(screen.getByText("This type of file isn’t opened")).toBeVisible();
  await expect.element(screen.getByText("Not loaded: 2")).toBeVisible();
});

test("a link waits for the person with the whole address in view", async () => {
  host.send.mockResolvedValue("D:\\site.html");
  const address = `https://example.org/?${"secret".repeat(200)}`;
  host.access.mockResolvedValue(page({ granted: true, link: { site: "example.org", address } }));
  const screen = await render(DocumentPage, { tab: "link" });
  const cancel = screen.getByRole("button", { name: "Cancel" });
  await expect.element(cancel).toHaveFocus();
  await expect.element(screen.getByText("example.org", { exact: true })).toBeVisible();
  await expect.element(screen.getByText(address)).toBeVisible();
  expect(host.hold).toHaveBeenCalled();
  const open = screen.getByRole("button", { name: "Open", exact: true });
  (open.element() as HTMLElement).click();
  expect(host.access).not.toHaveBeenCalledWith({ kind: "link", id: "link", open: true });
  host.access.mockResolvedValue(page({ granted: true }));
  await cancel.click();
  expect(host.access).toHaveBeenCalledWith({ kind: "link", id: "link", open: false });
  await expect.element(screen.getByRole("dialog")).not.toBeInTheDocument();
});

test("reloading presents the file again and ignores the page it replaced", async () => {
  let late!: (view: LocalFileAccess) => void;
  host.send.mockResolvedValue("D:\\site.html");
  host.access.mockReturnValueOnce(new Promise((resolve) => (late = resolve)));
  const screen = await render(DocumentPage, { tab: "again" });
  await vi.waitFor(() => expect(host.access).toHaveBeenCalledTimes(1));
  changed("again", true);
  await vi.waitFor(() => expect(presented()).toBe(2));
  late(page({ wanted: ["old.css"] }));
  await new Promise(requestAnimationFrame);
  await expect.element(screen.getByText(/needs files/)).not.toBeInTheDocument();
});
