import "$styles/global.css";
import { expect, test, vi } from "vitest";
import { flushSync } from "svelte";
import { render } from "vitest-browser-svelte";
import { userEvent } from "vitest/browser";
import { tabFixture, revision } from "$shared/testing/fixtures";
import { emitNativeEvent } from "$shared/testing/native-events";
import { events } from "$shared/ipc/native-events";
import TabRow from "../components/TabRow.svelte";

test("presentation sentinels expose the exact title and revision synchronously", async () => {
  const tab = tabFixture({ title: "  <img onerror=unsafe()> & title  " });
  const screen = await render(TabRow, {
    tab,
    active: true,
    splitCandidate: false,
    onSelect: vi.fn(),
    onClose: vi.fn(),
    onContextMenu: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    onPointerUp: vi.fn(),
    onPointerCancel: vi.fn(),
  });
  const row = screen.container.querySelector("[data-zephium-tab-id]")!;
  expect(row.getAttribute("data-zephium-tab-id")).toBe(tab.id);
  expect(row.getAttribute("data-zephium-tab-url")).toBe(tab.url);
  expect(row.getAttribute("data-zephium-projection-revision")).toBe(tab.projection_revision);
  const label = row.querySelector("[data-zephium-tab-label]")!;
  expect(label.textContent).toBe(tab.title);
  expect(label.childElementCount).toBe(0);
  // Validate the production scoped transport, including synchronous delivery.
  const received = vi.fn();
  const stop = await events.presentationTab.listen(received);
  const next = {
    tab: { ...tab, title: "Changed", projection_revision: revision(2) },
    active: tab.id,
  };
  flushSync(() => emitNativeEvent("presentationTab", next));
  expect(received).toHaveBeenCalledExactlyOnceWith({ payload: next });
  stop();
  emitNativeEvent("presentationTab", next);
  expect(received).toHaveBeenCalledTimes(1);
});

test("close buttons show on hover by default and on every row when chosen", async () => {
  const host = document.createElement("div");
  document.body.append(host);
  await render(TabRow, {
    target: host,
    props: {
      tab: tabFixture(),
      active: false,
      splitCandidate: false,
      onSelect: vi.fn(),
      onClose: vi.fn(),
      onContextMenu: vi.fn(),
      onPointerDown: vi.fn(),
      onPointerMove: vi.fn(),
      onPointerUp: vi.fn(),
      onPointerCancel: vi.fn(),
    },
  });
  const close = host.querySelector<HTMLElement>(".tab-close")!;
  const shown = () => getComputedStyle(close).opacity;
  await expect.poll(shown).toBe("0");
  host.dataset.closeButtons = "always";
  await expect.poll(shown).toBe("1");
  host.remove();
});

function renderRow(closable: boolean, tab = tabFixture({ title: "Docs" })) {
  const props = {
    tab,
    active: false,
    closable,
    splitCandidate: false,
    onSelect: vi.fn(),
    onClose: vi.fn(),
    onContextMenu: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    onPointerUp: vi.fn(),
    onPointerCancel: vi.fn(),
  };
  return { tab, props, screen: render(TabRow, props) };
}

test("a middle-click closes a row that has a close button, and only that", async () => {
  const { tab, props, screen } = renderRow(true);
  const row = (await screen).getByRole("button", { name: "Docs", exact: true });
  await userEvent.click(row, { button: "middle" });
  expect(props.onClose).toHaveBeenCalledExactlyOnceWith(tab.id);
  expect(props.onSelect).not.toHaveBeenCalled();
  await userEvent.click(row, { button: "right" });
  expect(props.onClose).toHaveBeenCalledTimes(1);
});

test("a middle press does not start autoscroll", async () => {
  const { screen } = renderRow(true);
  const row = (await screen).getByRole("button", { name: "Docs", exact: true }).element();
  const press = (button: number) => {
    const event = new MouseEvent("mousedown", { button, bubbles: true, cancelable: true });
    row.dispatchEvent(event);
    return event.defaultPrevented;
  };
  expect(press(1)).toBe(true);
  expect(press(0)).toBe(false);
});

test("a middle-click leaves a pinned row open", async () => {
  const { props, screen } = renderRow(false);
  await userEvent.click((await screen).getByRole("button", { name: "Docs", exact: true }), {
    button: "middle",
  });
  expect(props.onClose).not.toHaveBeenCalled();
});

test("uses a personal tab name without changing the native page-title sentinel", async () => {
  const tab = tabFixture({ title: "Website Title", custom_title: "My Personal Tab" });
  const screen = await render(TabRow, {
    tab,
    active: true,
    splitCandidate: false,
    onSelect: vi.fn(),
    onClose: vi.fn(),
    onContextMenu: vi.fn(),
    onPointerDown: vi.fn(),
    onPointerMove: vi.fn(),
    onPointerUp: vi.fn(),
    onPointerCancel: vi.fn(),
  });
  const label = screen.container.querySelector("[data-zephium-tab-label]")!;
  expect(label.textContent).toBe("Website Title");
  await expect
    .element(screen.getByRole("button", { name: "My Personal Tab", exact: true }))
    .toBeVisible();
  expect(screen.container.querySelector(".tab-label")?.textContent).toBe("My Personal Tab");
});

/** The contrast of the row's text with what is painted under it. */
function contrast(row: HTMLElement) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const paint = canvas.getContext("2d", { willReadFrequently: true })!;
  const luminance = (...layers: string[]) => {
    for (const layer of layers) {
      paint.fillStyle = layer;
      paint.fillRect(0, 0, 1, 1);
    }
    const [r, g, b] = [...paint.getImageData(0, 0, 1, 1).data].map((value) => {
      const channel = value / 255;
      return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
  };
  const ground = [
    getComputedStyle(row.parentElement!).backgroundColor,
    getComputedStyle(row, "::after").backgroundColor,
  ];
  const [under, text] = [
    luminance(...ground),
    luminance(...ground, getComputedStyle(row).color),
  ].sort((a, b) => b - a);
  return (under! + 0.05) / (text! + 0.05);
}

test.each([undefined, "red", "orange", "yellow", "green", "blue", "purple"])(
  "a tab inside a folder reads clearly in the light theme: %s",
  async (folderColor) => {
    document.documentElement.dataset.theme = "light";
    const host = document.createElement("ul");
    host.style.background = "var(--color-chrome)";
    // Clear of wherever an earlier test left the pointer.
    host.style.marginBlockStart = "240px";
    document.body.append(host);
    const props = {
      tab: tabFixture({ title: "Docs" }),
      active: false,
      splitCandidate: false,
      cover: "end" as const,
      folderColor,
      onSelect: vi.fn(),
      onClose: vi.fn(),
      onContextMenu: vi.fn(),
      onPointerDown: vi.fn(),
      onPointerMove: vi.fn(),
      onPointerUp: vi.fn(),
      onPointerCancel: vi.fn(),
    };
    try {
      await render(TabRow, { target: host, props });
      const row = host.querySelector<HTMLElement>(".browse-tab")!;
      await expect.poll(() => contrast(row)).toBeGreaterThanOrEqual(4.5);
    } finally {
      host.remove();
      delete document.documentElement.dataset.theme;
    }
  },
);

test("a cut file name can be read on hover", async () => {
  const file = tabFixture({ title: "report.html", content: "local_file" });
  const { screen } = renderRow(true, file);
  const row = (await screen).getByRole("button", { name: "report.html", exact: true });
  await expect.element(row).toHaveAttribute("title", "report.html");
});
