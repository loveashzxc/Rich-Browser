import "$styles/global.css";
import { afterEach, expect, test, vi } from "vitest";
import { render } from "vitest-browser-svelte";
import { page, userEvent } from "vitest/browser";
import { emitNativeEvent } from "$shared/testing/native-events";
import { uiCommands } from "$domain/ui-commands";
import Translation from "../components/Translation.svelte";

const native = vi.hoisted(() => ({
  calls: [] as string[],
  job: "",
  quote: 0,
  finish: (_value: string | null) => {},
  private: false,
  lang: "de",
  language: "de",
  selected: 0,
  silent: 0,
  show: (_change: { url?: string; loading?: boolean }) => {},
}));

vi.mock("$domain/tabs", async () => {
  const { SvelteMap } = await import("svelte/reactivity");
  const tab = new SvelteMap<string, unknown>();
  native.show = (change) => {
    for (const [key, value] of Object.entries(change)) tab.set(key, value);
  };
  return {
    tabs: {
      activeId: () => "tab-1",
      activeTab: () => ({
        url: tab.get("url") ?? "https://example.test/",
        loading: tab.get("loading") ?? false,
      }),
      profile: () => ({ id: "local", kind: native.private ? "incognito" : "default" }),
    },
  };
});
vi.mock("$session/tab-layout.svelte", () => ({
  showRequestPanel: () => {},
  hidePanel: () => {},
}));
vi.mock("$shared/ipc/bindings", async () => {
  const { mockBindings } = await import("$shared/testing/bindings");
  return mockBindings({
    translate: async (request) => {
      const { op, job } = JSON.parse(request) as { op: string; job: string };
      native.calls.push(op);
      switch (op) {
        case "catalog":
          return JSON.stringify({ sources: ["en", "de", "fr"], targets: ["en", "fr"] });
        case "info":
          if (native.silent > 0) {
            native.silent--;
            return null;
          }
          return JSON.stringify({
            lang: native.lang,
            doc: "doc-1",
            action: 0,
            selected: native.selected,
            job: native.job,
            from: native.job ? "de" : "",
            to: native.job ? "en" : "",
          });
        case "language":
          return JSON.stringify(native.language);
        case "quote":
          return String(native.quote);
        case "begin":
          native.job = job;
          return "false";
        case "restore":
          native.job = "";
          return "true";
        case "anchor":
          return JSON.stringify({ left: 80, top: 100, bottom: 130, scale: devicePixelRatio });
        case "selection":
          return JSON.stringify("<b>plain text</b>");
        case "download":
          return new Promise<string | null>((resolve) => (native.finish = resolve));
        case "progress":
          return "34000000";
        default:
          return "false";
      }
    },
  });
});
const oldTheme = document.documentElement.dataset.theme;
afterEach(async () => {
  uiCommands.dispose();
  localStorage.clear();
  native.show({ url: "https://example.test/", loading: false });
  native.job = "";
  native.lang = native.language = "de";
  native.selected = 0;
  native.silent = 0;
  native.private = false;
  native.quote = 0;
  native.calls.length = 0;
  if (oldTheme) document.documentElement.dataset.theme = oldTheme;
  else delete document.documentElement.dataset.theme;
  await page.viewport(1024, 768);
});
const icon = () => page.getByRole("button", { name: "Translate page", exact: true });
const asked = () => native.calls.filter((op) => op === "info").length;
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
async function mount() {
  await uiCommands.init();
  await render(Translation);
  await expect.poll(asked).toBeGreaterThan(0);
}
async function marked() {
  await expect.element(icon()).toHaveAccessibleDescription("Translate page?");
}
async function open() {
  await mount();
  await marked();
  await icon().click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("Translate page?");
}
const button = (name: string) => page.getByRole("button", { name, exact: true });
test("translates in place and restores without downloading when installed", async () => {
  await open();
  await button("Translate").click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("Page translated");
  await button("Show original").click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("Translate page?");
  expect(native.calls).toContain("begin");
  expect(native.calls).toContain("restore");
  expect(native.calls).not.toContain("download");
});
test("confirms size, shows progress and ignores a late completion after cancellation", async () => {
  native.quote = 73000000;
  await open();
  await button("Translate").click();
  const confirm = button("Download language (73 MB)");
  await expect.element(confirm).toBeVisible();
  expect(native.calls).not.toContain("download");
  await confirm.click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("34 of 73 MB");
  await button("Cancel").click();
  native.finish("true");
  await expect.element(page.getByRole("dialog")).toHaveTextContent("Translate page?");
  expect(native.calls).not.toContain("begin");
});
test("cancelling a selection download dismisses the pending popup", async () => {
  native.quote = 73000000;
  await open();
  emitNativeEvent("uiCommand", "translate.selection:tab-1");
  await button("Download language (73 MB)").click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("34 of 73 MB");
  await button("Cancel").click();
  native.finish("true");
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  expect(native.calls).toContain("release");
  expect(native.calls).not.toContain("selection");
});
test("a failed download is retryable without translating before verification", async () => {
  native.quote = 73000000;
  await open();
  await button("Translate").click();
  await button("Download language (73 MB)").click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("34 of 73 MB");
  native.finish(null);
  await expect.element(page.getByRole("alert")).toHaveTextContent("Check your connection");
  expect(native.calls).not.toContain("begin");
});
test("selection stays text, filters other tabs and closes on Escape", async () => {
  await open();
  await userEvent.keyboard("{Escape}");
  emitNativeEvent("uiCommand", "translate.selection:tab-2");
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  emitNativeEvent("uiCommand", "translate.selection:tab-1");
  await expect.element(page.getByRole("dialog")).toHaveTextContent("<b>plain text</b>");
  await expect.element(button("Auto: German")).toBeVisible();
  expect(document.querySelector('[role="dialog"] b')).toBeNull();
  await userEvent.keyboard("{Escape}");
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
});
for (const theme of ["light", "dark"]) {
  test("fits a narrow private window in " + theme, async () => {
    await page.viewport(316, 440);
    document.documentElement.dataset.theme = theme;
    native.private = true;
    await open();
    const card = page.getByRole("dialog");
    await expect.element(card).toBeVisible();
    await expect.element(page.getByRole("checkbox")).not.toBeInTheDocument();
    await expect
      .poll(() => {
        const box = card.element().getBoundingClientRect();
        return box.left >= 9 && box.right <= innerWidth - 9 && box.bottom <= innerHeight;
      })
      .toBe(true);
    if (import.meta.env.VITE_TRANSLATION_SHOTS) {
      await page.screenshot({ path: "../../../../../target/translation-" + theme + ".png" });
    }
  });
}
for (const lang of ["en", "de"]) {
  test("selecting text on a page in " + lang + " opens nothing, the menu does", async () => {
    native.lang = lang;
    await mount();
    native.selected++;
    await pause(1500);
    await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
    expect(native.calls).not.toContain("anchor");
    emitNativeEvent("uiCommand", "translate.selection:tab-1");
    await expect.element(page.getByRole("dialog")).toBeVisible();
  });
}
test("a foreign page only marks the button until it is pressed", async () => {
  await mount();
  await marked();
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  await icon().click();
  await page.getByRole("checkbox", { name: "Never offer on this site" }).click();
  await expect.element(icon()).not.toHaveAccessibleDescription();
});
test("a page in the reader's language is not marked", async () => {
  native.lang = "en";
  await mount();
  await expect.element(icon()).not.toHaveAccessibleDescription();
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
});
test("a language always translated is translated without a card", async () => {
  localStorage.setItem("rich.translation.local.always.de", "1");
  await mount();
  await expect.poll(() => native.calls).toContain("begin");
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
});
test("a language always translated but not on disk only marks the button", async () => {
  localStorage.setItem("rich.translation.local.always.de", "1");
  native.quote = 73000000;
  await mount();
  await expect.poll(() => native.calls).toContain("quote");
  await marked();
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  expect(native.calls).not.toContain("download");
});
test("a page is left alone until its card is open or it is translated", async () => {
  await mount();
  await marked();
  await pause(1500);
  expect(asked()).toBe(1);
  await icon().click();
  await expect.poll(asked).toBeGreaterThan(2);
  await userEvent.keyboard("{Escape}");
  await expect.element(page.getByRole("dialog")).not.toBeInTheDocument();
  await pause(300);
  const closed = asked();
  await pause(1500);
  expect(asked()).toBe(closed);
  await icon().click();
  await button("Translate").click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("Page translated");
  await userEvent.keyboard("{Escape}");
  const translated = asked();
  await expect.poll(asked).toBeGreaterThan(translated + 1);
});
test("moving inside a site and the end of a load each ask the page again", async () => {
  native.lang = "en";
  await mount();
  await expect.element(icon()).not.toHaveAccessibleDescription();
  native.lang = "de";
  native.show({ url: "https://example.test/next" });
  await marked();
  native.lang = "";
  native.show({ url: "https://example.test/slow", loading: true });
  await expect.element(icon()).not.toHaveAccessibleDescription();
  native.lang = "de";
  native.show({ loading: false });
  await marked();
});

test("a page not shown yet is asked again, and one that never answers is left alone", async () => {
  native.silent = 3;
  await mount();
  await expect.element(icon()).toHaveClass("offered");
  native.silent = Infinity;
  native.show({ url: "https://example.test/next" });
  await pause(1500);
  const settled = asked();
  await pause(1500);
  expect(asked()).toBe(settled);
});

const pressed = (name: string) => page.getByRole("button", { name, exact: true, pressed: true });

test("automatic comes first, and a hand choice lasts for the page it was made on", async () => {
  await open();
  await button("Auto · German").click();
  await expect.element(pressed("Auto · German")).toBeVisible();
  const names = [...document.querySelectorAll(".menu button")].map((item) =>
    item.textContent.replace(/\s+/gu, " ").trim(),
  );
  expect(names).toEqual(["Auto · German", "French", "German"]);
  await button("French").click();
  await expect.element(button("French")).toBeVisible();
  await button("French").click();
  await button("Auto · German").click();
  await expect.element(button("Auto · German")).toBeVisible();
  await button("Auto · German").click();
  await button("French").click();
  native.show({ url: "https://example.test/next" });
  await marked();
  await icon().click();
  await expect.element(button("Auto · German")).toBeVisible();
});
test("an unclear language is asked for, not guessed", async () => {
  native.lang = "";
  await mount();
  await expect.element(icon()).not.toHaveAccessibleDescription();
  await icon().click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("Choose it");
  await expect.element(button("Translate")).toBeDisabled();
  await button("Auto").click();
  await button("German").click();
  await expect.element(button("Translate")).toBeEnabled();
});
test("a selection is read in its own language, and an unclear one asks first", async () => {
  native.lang = "en";
  native.language = "fr";
  await mount();
  emitNativeEvent("uiCommand", "translate.selection:tab-1");
  await expect.element(button("Auto: French")).toBeVisible();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("<b>plain text</b>");
  await userEvent.keyboard("{Escape}");
  native.language = "";
  native.calls.length = 0;
  emitNativeEvent("uiCommand", "translate.selection:tab-1");
  await expect.element(page.getByRole("status")).toHaveTextContent("Choose it");
  expect(native.calls).not.toContain("selection");
  await button("German").click();
  await expect.element(page.getByRole("dialog")).toHaveTextContent("<b>plain text</b>");
});

test("the languages stand on one line, and a long name makes its field taller, not cut", async () => {
  await open();
  const [source, target] = [...document.querySelectorAll<HTMLElement>(".pair .lang")] as [
    HTMLElement,
    HTMLElement,
  ];
  const width = (element: HTMLElement) => element.getBoundingClientRect().width;
  const height = (element: HTMLElement) => element.getBoundingClientRect().height;
  expect([width(source), width(target)].map(Math.round)).toEqual([166, 110]);
  expect([height(source), height(target)]).toEqual([36, 36]);
  expect(target.getBoundingClientRect().left - source.getBoundingClientRect().right).toBeCloseTo(
    32,
    0,
  );
  source.querySelector("span")!.append(", traditional (Hong Kong)");
  expect(height(source)).toBeGreaterThanOrEqual(46);
  expect(source.scrollWidth).toBeLessThanOrEqual(source.clientWidth);
});
