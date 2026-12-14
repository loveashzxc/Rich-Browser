import { chromium } from "playwright";
import { readFile, writeFile } from "node:fs/promises";

const icons = new URL("../../desktop/icons/", import.meta.url);
const sizes = [16, 24, 32, 48, 64, 128, 256];
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  for (const theme of ["light", "dark"]) {
    const svg = await readFile(new URL(`app-${theme}.svg`, icons), "utf8");
    const header = Buffer.alloc(6 + sizes.length * 16);
    header.writeUInt16LE(1, 2);
    header.writeUInt16LE(sizes.length, 4);
    let offset = header.length;
    const frames = [];
    for (const [index, size] of sizes.entries()) {
      await page.setViewportSize({ width: size, height: size });
      await page.setContent(`<style>body{margin:0}svg{display:block;width:100%}</style>${svg}`);
      const png = await page.screenshot({ omitBackground: true });
      const entry = 6 + 16 * index;
      header[entry] = header[entry + 1] = size % 256;
      header.writeUInt16LE(1, entry + 4);
      header.writeUInt16LE(32, entry + 6);
      header.writeUInt32LE(png.length, entry + 8);
      header.writeUInt32LE(offset, entry + 12);
      offset += png.length;
      frames.push(png);
      if (theme === "dark" && [32, 128, 256].includes(size)) {
        const name = size === 256 ? "128x128@2x" : `${size}x${size}`;
        await writeFile(new URL(name + ".png", icons), png);
        if (size !== 32) {
          const suffix = size === 256 ? "@2x" : "";
          await writeFile(new URL(`../public/zephium-icon${suffix}.png`, import.meta.url), png);
        }
      }
    }
    await writeFile(
      new URL(theme === "dark" ? "icon.ico" : "light.ico", icons),
      Buffer.concat([header, ...frames]),
    );
  }
} finally {
  await browser.close();
}
