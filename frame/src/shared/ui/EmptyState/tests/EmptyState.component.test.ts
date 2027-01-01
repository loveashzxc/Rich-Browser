import { afterEach, expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import "$styles/global.css";
import EmptyState from "$shared/ui/EmptyState";
import type { DrawingName } from "$shared/ui/Drawing";

const names: DrawingName[] = [
  "downloads",
  "bookmarks",
  "history",
  "notes",
  "tasks",
  "passwords",
  "extensions",
  "not-found",
];
afterEach(() => delete document.documentElement.dataset.theme);

test("every drawing has its own lines and takes the approved accent in both themes", async () => {
  const seen = new Set<string>();
  for (const drawing of names) {
    const screen = await render(EmptyState, { title: "Empty", description: "Nothing", drawing });
    const svg = screen.container.querySelector("svg")!;
    expect(svg.getAttribute("aria-hidden")).toBe("true");
    expect(svg.getBoundingClientRect().width).toBe(72);
    seen.add(svg.innerHTML);
    const accent = svg.querySelector(".accent path")!;
    document.documentElement.dataset.theme = "light";
    expect(getComputedStyle(accent).stroke).toBe("rgb(169, 66, 41)");
    document.documentElement.dataset.theme = "dark";
    expect(getComputedStyle(accent).stroke).toBe("rgb(255, 158, 124)");
    await screen.unmount();
  }
  expect(seen.size).toBe(names.length);
});
