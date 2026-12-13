import { expect, test } from "vitest";
import { render } from "vitest-browser-svelte";
import { page } from "vitest/browser";
import "$styles/global.css";
import NewTabHost from "./NewTabHost.svelte";

test("the identity is centred on the page and the caption carries the computed Folio type", async () => {
  const screen = await render(NewTabHost);
  screen.container.style.cssText = "width:1280px;block-size:800px;position:relative;";
  const pageEl = screen.container.querySelector<HTMLElement>(".newtab")!;
  const identity = screen.container.querySelector<HTMLElement>(".identity")!;
  const letter = screen.container.querySelector<HTMLElement>(".letter")!;
  const caption = identity.querySelector<HTMLElement>("span")!;

  const pageRect = pageEl.getBoundingClientRect();
  const identityRect = identity.getBoundingClientRect();
  const letterRect = letter.getBoundingClientRect();
  const centre = (rect: DOMRect) => rect.left + rect.width / 2;
  // The reference centres the block on the page (2560-light-density1:
  // identity x 1222.76 w 114.48 in a 2560 window); no 6px drift.
  expect(Math.abs(centre(identityRect) - centre(pageRect))).toBeLessThan(1.5);
  expect(Math.abs(centre(letterRect) - centre(identityRect))).toBeLessThan(1.5);
  expect(Math.round(letterRect.width)).toBe(72);
  expect(Math.abs(identityRect.width - 114.48)).toBeLessThan(3);

  const type = getComputedStyle(caption);
  expect(type.fontSize).toBe("21px");
  expect(type.fontWeight).toBe("600");
  expect(Number.parseFloat(type.letterSpacing)).toBeCloseTo(-0.735, 2);
  expect(type.lineHeight).toBe("29.4px");
  expect(caption.textContent).toBe("Rich Browser");

  await page.viewport(1400, 900);
  document.documentElement.dataset.theme = "dark";
  await page
    .elementLocator(pageEl)
    .screenshot({ path: "../../../../../target/newtab-identity-dark.png" });
  document.documentElement.dataset.theme = "light";
  await page
    .elementLocator(pageEl)
    .screenshot({ path: "../../../../../target/newtab-identity-light.png" });
  delete document.documentElement.dataset.theme;
});
