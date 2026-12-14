import { expect, test } from "vitest";

const catalogs = import.meta.glob<Record<string, unknown>>("../../../../messages/*.json", {
  eager: true,
  import: "default",
});

/** The only strings that may name the project Rich Browser is built on: its
 *  licence line, and the import that reads its data. */
const UPSTREAM = ["folio_license", "rich_transfer_scope"];

test("no catalog calls the browser by the upstream name", () => {
  expect(Object.keys(catalogs).length).toBeGreaterThanOrEqual(13);
  const named = Object.entries(catalogs).flatMap(([file, messages]) =>
    Object.entries(messages)
      .filter(([key, value]) => !UPSTREAM.includes(key) && /zephium/iu.test(JSON.stringify(value)))
      .map(([key]) => `${file.split("/").at(-1)}: ${key}`),
  );
  expect(named).toEqual([]);
});
