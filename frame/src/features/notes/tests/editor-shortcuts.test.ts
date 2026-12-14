import { expect, test, vi } from "vitest";
import { MARKS } from "../lib/editor/marks";
import { BLOCKS } from "../lib/editor/blocks";
import { shortcutHint, deleteShortcut } from "../lib/platform";

vi.mock("../lib/editor/behaviour", () => ({ toggleChecklist: vi.fn() }));
vi.mock("@hugeicons/core-free-icons", () => ({ CheckListIcon: [], TextIcon: [] }));
test("editor hints name Windows control keys", () => {
  expect(MARKS.map((mark) => mark.hint)).toEqual(["Ctrl+B", "Ctrl+I", "Ctrl+Shift+X", "Ctrl+E"]);
  expect(BLOCKS.find((block) => block.id === "title")?.hint).toBe("Ctrl+Alt+1");
  expect(shortcutHint("CmdOrCtrl+B")).toBe("Ctrl+B");
});

test("note deletion uses the platform modifier", () => {
  for (const key of ["Backspace", "Delete"]) {
    expect(deleteShortcut({ key, ctrlKey: true, metaKey: false })).toBe(true);
    expect(deleteShortcut({ key, ctrlKey: false, metaKey: true })).toBe(false);
  }
});
