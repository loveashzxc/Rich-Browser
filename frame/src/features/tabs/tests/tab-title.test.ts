import { expect, test } from "vitest";
import * as m from "$shared/i18n/messages";
import { tabTitle } from "../lib/tab-icon";

const page = { url: "", failure: null, custom_title: null };

test("the browser's own pages are named in the interface's language", () => {
  expect(tabTitle({ ...page, title: "Extensions", content: "extensions" })).toBe(
    m.webext_page_title(),
  );
  expect(tabTitle({ ...page, title: "Settings", content: "settings" })).toBe(m.menu_settings());
  expect(tabTitle({ ...page, title: "Page Source", content: "source" })).toBe("Page Source");
  expect(tabTitle({ ...page, title: "Settings", content: "settings", custom_title: "Mine" })).toBe(
    "Mine",
  );
});
