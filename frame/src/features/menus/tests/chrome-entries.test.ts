import { expect, test } from "vitest";
import { ArrowUpRight01Icon, Globe02Icon, PuzzleIcon } from "@hugeicons/core-free-icons";
import type { ChromeMenuItemView } from "$shared/ipc/bindings";
import { chromeEntries } from "../lib/chrome-entries";

const item = (label: string, rest: Partial<ChromeMenuItemView> = {}): ChromeMenuItemView => ({
  kind: "item",
  parent: null,
  label,
  glyph: null,
  icon: null,
  site: null,
  accelerator: null,
  checked: null,
  enabled: true,
  danger: false,
  ...rest,
});
const separator = item("", { kind: "separator", enabled: false });

test("rows keep native's order, words and numbers", () => {
  const entries = chromeEntries(
    [
      item("Open", { glyph: "open", accelerator: "CmdOrCtrl+Shift+N" }),
      separator,
      item("Delete", { danger: true, enabled: false }),
      item("Compact", { checked: true }),
    ],
    () => null,
  );
  expect(entries).toEqual([
    {
      kind: "item",
      id: "0",
      label: "Open",
      icon: ArrowUpRight01Icon,
      hint: "Ctrl+Shift+N",
      danger: false,
      disabled: false,
    },
    { kind: "separator" },
    { kind: "item", id: "2", label: "Delete", icon: undefined, danger: true, disabled: true },
    {
      kind: "item",
      id: "3",
      label: "Compact",
      icon: undefined,
      checked: true,
      danger: false,
      disabled: false,
    },
  ]);
});

test("nested rows stand under their own and keep their numbers", () => {
  const entries = chromeEntries(
    [
      item("Move", { kind: "submenu" }),
      item("One", { parent: 0 }),
      item("Two", { parent: 0 }),
      item("Close"),
    ],
    () => null,
  );
  expect(entries).toMatchObject([
    {
      kind: "submenu",
      label: "Move",
      entries: [
        { id: "1", label: "One" },
        { id: "2", label: "Two" },
      ],
    },
    { id: "3", label: "Close" },
  ]);
});

test("a folder's colours are one row to pick from, by native's numbers", () => {
  const entries = chromeEntries(
    [
      item("Rename"),
      item("Folder Color", { kind: "swatches" }),
      item("No Color", { parent: 1, checked: false }),
      item("Blue", { parent: 1, checked: true }),
      item("Close"),
    ],
    () => null,
  );
  expect(entries).toMatchObject([
    { id: "0" },
    {
      kind: "swatches",
      label: "Folder Color",
      choices: [
        { id: "2", label: "No Color", checked: false },
        { id: "3", label: "Blue", checked: true },
      ],
    },
    { id: "4" },
  ]);
});

test("a history row carries its site's mark, and the globe until there is one", () => {
  const image = {} as ImageData;
  const rows = [
    item("Known", { glyph: "site", site: "https://known.example/a" }),
    item("Unknown", { glyph: "site", site: "https://unknown.example/" }),
  ];
  const [known, unknown] = chromeEntries(rows, (address) =>
    address.includes("//known") ? { image, tone: "dark" } : null,
  );
  expect(known).toMatchObject({ site: { image, tone: "dark" }, icon: Globe02Icon });
  expect(unknown).not.toHaveProperty("site");
  expect(unknown).toMatchObject({ icon: Globe02Icon });
});

test("an extension whose picture is malformed keeps the puzzle piece", () => {
  const [entry] = chromeEntries([item("Notes", { glyph: "extension", icon: "AAAA" })], () => null);
  expect(entry).not.toHaveProperty("site");
  expect(entry).toMatchObject({ icon: PuzzleIcon });
});
