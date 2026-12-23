import { expect, test } from "vitest";
import type { PageMenuCommandView, PageMenuItemView } from "$shared/ipc/bindings";
import { pageEntries } from "../lib/page-entries";

const item = (
  command: PageMenuCommandView,
  rest: Partial<PageMenuItemView> = {},
): PageMenuItemView => ({
  command,
  parent: null,
  label: null,
  checked: null,
  selectable: true,
  ...rest,
});
const shape = (
  items: PageMenuItemView[],
  keys: (...ids: string[]) => string | undefined = () => undefined,
) =>
  pageEntries(items, keys).map((entry) => {
    if (entry.kind === "separator") return "-";
    if (entry.kind === "item")
      return `${entry.id} ${entry.label}${entry.hint ? ` ${entry.hint}` : ""}`;
    return entry.kind === "submenu" ? entry : entry.label;
  });

test("rows keep native's order and numbers, with a line between kinds", () => {
  expect(
    shape([item("open_link_in_new_tab"), item("save_image"), item("copy"), item("inspect")]),
  ).toEqual([
    "0 Open in New Tab",
    "-",
    "1 Save Image As…",
    "-",
    "2 Copy Ctrl+C",
    "-",
    "3 Inspect Element",
  ]);
});

test("each place offers what the browser itself does there", () => {
  const rows = (...commands: PageMenuCommandView[]) =>
    shape(
      commands.map((command) =>
        item(command, command === "search_selection" ? { label: "mountain lakes" } : {}),
      ),
    );
  expect(
    rows(
      "open_link_in_new_tab",
      "open_link_beside",
      "open_link_private",
      "copy_link_address",
      "save_link",
      "inspect",
    ),
  ).toEqual([
    "0 Open in New Tab",
    "1 Open Side by Side",
    "2 Open in Private Window",
    "-",
    "3 Copy Link",
    "4 Save As…",
    "-",
    "5 Inspect Element",
  ]);
  expect(rows("copy", "search_selection", "print_page", "inspect")).toEqual([
    "0 Copy Ctrl+C",
    "1 Find “mountain lakes”",
    "-",
    "2 Print…",
    "3 Inspect Element",
  ]);
  expect(
    rows(
      "back",
      "forward",
      "reload",
      "bookmark_page",
      "copy_page_address",
      "save_page",
      "print_page",
      "inspect",
    ),
  ).toEqual([
    "0 Back",
    "1 Forward",
    "2 Reload",
    "-",
    "3 Add to Bookmarks",
    "4 Copy Page Address",
    "-",
    "5 Save Page…",
    "6 Print…",
    "7 Inspect Element",
  ]);
});

test("a browser command shows the keys it has now, or none", () => {
  const keys = (...ids: string[]) => (ids.includes("nav.reload") ? "Ctrl+R" : undefined);
  expect(shape([item("back"), item("reload")], keys)).toEqual(["0 Back", "1 Reload Ctrl+R"]);
});

test("long mixed menus keep native ids and the checked media actions in More tools", () => {
  const rows = pageEntries(
    [
      item("open_link_in_new_tab"),
      item("save_link"),
      item("copy_link_address"),
      item("save_image"),
      item("copy_image_address"),
      item("loop", { checked: true }),
      item("picture_in_picture"),
      item("copy"),
      item("inspect"),
    ],
    () => undefined,
  );
  expect(rows.at(-1)).toMatchObject({
    kind: "submenu",
    label: "More tools",
    entries: [{ id: "1" }, { id: "4" }, { id: "5", checked: true }, { id: "8" }],
  });
  expect(rows.flatMap((row) => (row.kind === "item" ? [row.id] : []))).toEqual([
    "0",
    "2",
    "3",
    "6",
    "7",
  ]);
  expect(rows.some((row, i) => row.kind === "separator" && rows[i - 1]?.kind === "separator")).toBe(
    false,
  );
});

test("a switch says whether it is on", () => {
  expect(pageEntries([item("loop", { checked: true })], () => undefined)).toMatchObject([
    { kind: "item", id: "0", label: "Loop", checked: true },
  ]);
});

test("what extensions add stands under one row, nested as they nest it", () => {
  const entries = pageEntries(
    [
      item("reload"),
      item("extension", { label: "Notes", selectable: false }),
      item("extension", { label: "Clip page", parent: 1 }),
      item("extension", { label: "Follow", parent: 1, checked: false }),
      item("extension", { label: "Translate" }),
      item("inspect"),
    ],
    () => undefined,
  );
  expect(entries.filter((entry) => entry.kind !== "separator")).toMatchObject([
    { id: "0" },
    {
      kind: "submenu",
      label: "Extensions",
      entries: [
        {
          kind: "submenu",
          label: "Notes",
          entries: [
            { kind: "item", id: "2", label: "Clip page" },
            { kind: "item", id: "3", label: "Follow", checked: false },
          ],
        },
        { kind: "item", id: "4", label: "Translate" },
      ],
    },
    { id: "5" },
  ]);
});

test("translation names its service and greys out a selection too long to send", () => {
  const entries = pageEntries(
    [{ ...item("translate_selection"), selectable: false }],
    () => undefined,
  );
  expect(entries[0]).toMatchObject({
    label: "Translate with Google Translate",
    disabled: true,
  });
});
