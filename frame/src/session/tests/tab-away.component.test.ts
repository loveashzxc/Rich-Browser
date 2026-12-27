import { afterEach, expect, test, vi } from "vitest";
import { commands } from "$shared/ipc/bindings";
import { RowDrag } from "../row-drag.svelte";
import { carry, hovered } from "../tab-away";

vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    tabDragStart: vi.fn(async () => false),
    tabDragMove: vi.fn(async () => undefined),
    tabDragOver: vi.fn(async () => undefined),
    tabDragSpot: vi.fn(async () => undefined),
    tabDragRelease: vi.fn(async () => undefined),
    tabDragCancel: vi.fn(async () => undefined),
  });
});
vi.mock("$domain/tabs", () => ({
  tabs: {
    tabs: () => [{ id: "one", title: "First", url: "https://one.test" }],
    dragOver: vi.fn(),
  },
}));
vi.mock("$domain/favicons", () => ({ favicons: { image: () => null } }));

let drag: RowDrag | undefined;
let list: HTMLElement | undefined;

afterEach(() => {
  drag?.abandon();
  drag = undefined;
  hovered(null);
  list?.remove();
  list = undefined;
  vi.clearAllMocks();
});

function pending<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => (resolve = done));
  return { promise, resolve };
}

function folderDrag() {
  const drop = vi.fn();
  drag = new RowDrag({
    list: () => list,
    reorder: () => null,
    folder: () => ({ name: "Trip", tabs: 3 }),
    drop,
  });
  drag.down(new PointerEvent("pointerdown", { pointerId: 7 }), "folder");
  drag.move(new PointerEvent("pointermove", { pointerId: 7, clientX: 24 }));
  return { gesture: drag, drop };
}

test("cancelling a folder before start replies also cancels the late native drag", async () => {
  const start = pending<boolean>();
  vi.mocked(commands.tabDragStart).mockReturnValueOnce(start.promise);
  const { gesture, drop } = folderDrag();
  await vi.waitFor(() =>
    expect(commands.tabDragStart).toHaveBeenCalledExactlyOnceWith(
      "folder",
      false,
      expect.objectContaining({ title: "Trip", count: expect.stringContaining("3") }),
    ),
  );
  gesture.abandon();
  expect(commands.tabDragCancel).not.toHaveBeenCalled();
  start.resolve(false);
  await vi.waitFor(() => expect(commands.tabDragCancel).toHaveBeenCalledTimes(1));
  expect(commands.tabDragRelease).not.toHaveBeenCalled();
  expect(drop).not.toHaveBeenCalled();
});

test("a folder released outside its list waits for the pending move and never drops locally", async () => {
  const move = pending<void>();
  vi.mocked(commands.tabDragMove).mockReturnValueOnce(move.promise);
  const { gesture, drop } = folderDrag();
  await vi.waitFor(() => expect(commands.tabDragStart).toHaveBeenCalledOnce());
  gesture.move(new PointerEvent("pointermove", { pointerId: 7, clientX: 64 }));
  await vi.waitFor(() => expect(commands.tabDragMove).toHaveBeenCalledWith(false));
  gesture.up(new PointerEvent("pointerup", { pointerId: 7, clientX: 64 }));
  await Promise.resolve();
  expect(commands.tabDragRelease).not.toHaveBeenCalled();
  move.resolve();
  await vi.waitFor(() => expect(commands.tabDragRelease).toHaveBeenCalledExactlyOnceWith(false));
  expect(commands.tabDragCancel).not.toHaveBeenCalled();
  expect(drop).not.toHaveBeenCalled();
});

test("a lone tab stays with its moving window after leaving the lists", async () => {
  vi.mocked(commands.tabDragStart).mockResolvedValueOnce(true);
  const away = await carry("one", false);
  expect(away?.move(true)).toBe(true);
  expect(away?.move(false)).toBe(false);
  expect(away?.move(true)).toBe(false);
  expect(away?.release(true)).toBe(false);
  await vi.waitFor(() => expect(commands.tabDragRelease).toHaveBeenCalledExactlyOnceWith(false));
});

test("hover reports a place once and leaving clears both the line and the remembered place", () => {
  list = document.body.appendChild(document.createElement("ul"));
  list.dataset.folderDropSection = "today";
  list.dataset.tabsDrop = "";
  list.style.cssText = "position:fixed;left:40px;top:40px;margin:0;padding:0;width:200px";
  const row = list.appendChild(document.createElement("li"));
  row.dataset.zephiumTabId = "one";
  row.style.height = "40px";
  const point = { x: 55, y: 45, drag: 4 };
  hovered(point);
  hovered({ ...point, x: 65 });
  expect(commands.tabDragSpot).toHaveBeenCalledExactlyOnceWith(4, true, "one");
  expect(document.querySelectorAll("[data-tab-drop-mark]")).toHaveLength(1);
  hovered(null);
  expect(document.querySelector("[data-tab-drop-mark]")).toBeNull();
  hovered(point);
  expect(commands.tabDragSpot).toHaveBeenCalledTimes(2);
});
