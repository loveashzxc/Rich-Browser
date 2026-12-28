#!/usr/bin/env node
// Builds the Windows setup file in one go: the window (crates/rich-setup), the
// browser in its silent NSIS installer, and the one file that holds both.
//
//   node scripts/build-setup.mjs [--config OVERLAY.json] [--out FOLDER]
//
// --config takes the same Tauri overlay as `tauri build --config`, for an
// installer with an identity of its own. Run it with pnpm's dependencies
// installed. The file is not signed. Signing appends to a program, so it has to
// happen before the installer is attached, or the window has to learn to look
// for the attachment in front of a signature.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";
import { releaseKeys } from "./release/update-keys.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const desktop = join(root, "desktop");

function run(command, args, options = {}) {
  console.log(`> ${command} ${args.join(" ")}`);
  const result = spawnSync(command, args, {
    stdio: "inherit",
    cwd: root,
    ...options,
  });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}

if (process.platform !== "win32") {
  console.error("The setup file is for Windows and is built on Windows.");
  process.exit(1);
}

const { values } = parseArgs({
  options: { config: { type: "string" }, out: { type: "string" } },
});
const overlay = values.config ? resolve(values.config) : undefined;
const read = (path) => JSON.parse(readFileSync(path, "utf8"));
const base = read(join(desktop, "tauri.conf.json"));
const custom = overlay ? read(overlay) : {};
const product = custom.productName ?? base.productName;
const version = custom.version ?? base.version;
if ((custom.identifier ?? base.identifier) === "app.richbrowser") {
  try {
    releaseKeys();
  } catch {
    console.error("Сборка остановлена. Укажите два разных открытых ключа Ed25519 в desktop/src/updates/keys.json.");
    process.exit(1);
  }
}
const program = `${custom.mainBinaryName ?? base.mainBinaryName}.exe`;

const target = resolve(process.env.CARGO_TARGET_DIR ?? join(root, "target"));
const release = join(target, "release");
const work = join(release, "rich-setup-files");
mkdirSync(work, { recursive: true });

// 1. The window. Without an attachment it is the one that removes the browser,
// so a copy goes into the installer.
run("cargo", ["build", "--release", "--locked", "--package", "rich-setup"], {
  env: { ...process.env, RICH_SETUP_CONFIG: overlay ?? "" },
});
// Tauri drops the drive letter of a resource, so it has to lie beside its
// configuration, not in a target folder that may be on another drive. Git
// ignores *.local.
const window = join(desktop, "windows", "remove-window.local");
copyFileSync(join(release, "rich-setup.exe"), window);
process.on("exit", () => rmSync(window, { force: true }));

// 2. The browser and its NSIS installer.
const resources = join(work, "resources.json");
writeFileSync(
  resources,
  JSON.stringify({
    bundle: {
      resources: { "windows/remove-window.local": "RichBrowser-Remove.exe" },
    },
  }),
);
const started = Date.now();
run(
  process.execPath,
  [
    join(desktop, "node_modules/@tauri-apps/cli/tauri.js"),
    "build",
    "--bundles",
    "nsis",
    ...(overlay ? ["--config", overlay] : []),
    "--config",
    resources,
    "--",
    "--locked",
  ],
  { cwd: desktop },
);
const bundles = join(release, "bundle", "nsis");
const installers = readdirSync(bundles).filter(
  (name) =>
    name.startsWith(`${product}_${version}_`) &&
    name.endsWith("-setup.exe") &&
    statSync(join(bundles, name)).mtimeMs >= started,
);
if (installers.length !== 1) {
  console.error(`Expected one new installer, found ${installers.length}.`);
  process.exit(1);
}

// 3. One file: the window, the installer, and the trailer that
// crates/rich-setup/src/payload.rs reads.
const installer = readFileSync(join(bundles, installers[0]));
const programSize = statSync(join(release, program)).size;
// The licences, icon and uninstaller are well under a megabyte.
const installedSize = programSize + statSync(window).size + 1024 * 1024;
const numbers = Buffer.alloc(24);
[installer.length, programSize, installedSize].forEach((number, index) => {
  numbers.writeBigUInt64LE(BigInt(number), index * 8);
});
const setup = Buffer.concat([
  readFileSync(window),
  installer,
  createHash("sha256").update(installer).digest(),
  numbers,
  Buffer.from("RICH-SETUP-PACK1", "ascii"),
]);
const out = values.out ? resolve(values.out) : join(release, "bundle", "setup");
mkdirSync(out, { recursive: true });
const name = `${product.replace(/\s+/g, "")}-Setup-${version}-unsigned.exe`;
const file = join(out, name);
if (values.out && existsSync(file)) {
  console.error(`${file} already exists.`);
  process.exit(1);
}
writeFileSync(file, setup);
console.log(file);
console.log(`${setup.length} bytes`);
console.log(`sha256 ${createHash("sha256").update(setup).digest("hex")}`);
