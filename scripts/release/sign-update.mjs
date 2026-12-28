import { createHash, createPrivateKey, sign, verify } from "node:crypto";
import { createReadStream, readFileSync, statSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { execFileSync } from "node:child_process";
import { releaseKeys, password } from "./update-keys.mjs";

const domain = Buffer.from("rich-update-v1\0");
export async function seal({ file, version, notes, slot, encrypted, phrase, keys }) {
  if (!/^(?:0|[1-9]\d{0,4})(?:\.(?:0|[1-9]\d{0,4})){2}$/.test(version) ||
      version.split(".").some((x) => Number(x) > 65535) ||
      basename(file) !== "RichBrowser-Setup-" + version + "-unsigned.exe" ||
      ![1, 2].includes(slot)) throw Error("Unexpected release");
  if (Object.keys(notes).sort().join() !== "en,ru" || ![notes.ru, notes.en].every(
    (v) => Array.isArray(v) && v.length >= 1 && v.length <= 6 &&
    v.every((s) => typeof s === "string" && s.trim() && [...s].length <= 180 && !/[\p{Cc}\u202a-\u202e\u2066-\u2069]/u.test(s))
  )) throw Error("Invalid notes");
  const limit = 512 * 1024 * 1024;
  const st = statSync(file);
  if (!st.isFile() || !st.size || st.size > limit) throw Error("Invalid size");
  const hash = createHash("sha256");
  let size = 0;
  for await (const chunk of createReadStream(file)) {
    size += chunk.length;
    if (size > limit) throw Error("File changed");
    hash.update(chunk);
  }
  if (size !== st.size) throw Error("File changed");
  const payload = Buffer.from(JSON.stringify({
    product: "app.richbrowser", channel: "stable", version, file: basename(file), size,
    sha256: hash.digest("hex"), published: Math.floor(Date.now() / 1000), notes
  }));
  if (!encrypted.toString().startsWith("-----BEGIN ENCRYPTED PRIVATE KEY-----")) throw Error("Encrypted PKCS8 required");
  const privateKey = createPrivateKey({ key: encrypted, passphrase: phrase });
  if (privateKey.asymmetricKeyType !== "ed25519") throw Error("Ed25519 required");
  const bytes = Buffer.concat([domain, payload]);
  const signature = sign(null, bytes, privateKey);
  if (!verify(null, bytes, keys[slot - 1], signature)) throw Error("Key mismatch");
  return JSON.stringify({ payload: payload.toString("base64"), key: slot, signature: signature.toString("base64") });
}

async function main() {
  if (process.argv.length !== 6) throw Error("Expected installer, notes, slot and encrypted key file");
  const [input, text, slot, pem] = process.argv.slice(2);
  const file = resolve(input);
  const keys = releaseKeys();
  const version = JSON.parse(readFileSync(new URL("../../desktop/tauri.conf.json", import.meta.url))).version;
  const cargo = readFileSync(new URL("../../desktop/Cargo.toml", import.meta.url), "utf8");
  const actual = execFileSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command",
    "(Get-Item -LiteralPath $env:RICH_ARTIFACT -ErrorAction Stop).VersionInfo.ProductVersion"],
    { encoding: "utf8", windowsHide: true, env: { ...process.env, RICH_ARTIFACT: file } }).trim();
  if (version !== actual || /^version = "([^"]+)"$/m.exec(cargo)?.[1] !== version) throw Error("Wrong version");
  const notes = JSON.parse(readFileSync(text, "utf8"));
  const encrypted = readFileSync(pem);
  const phrase = await password("Пароль для подписи (ввод скрыт) ");
  try {
    const wire = await seal({file, version, notes, slot: Number(slot), encrypted, phrase, keys});
    writeFileSync(join(dirname(file), "rich-update.json"), wire, { flag: "wx" });
    console.log("Подпись rich-update.json проверена.");
  } finally { phrase.fill(0); }
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href)
  main().catch(() => {
    console.error("Подпись не создана. Проверьте версию, файл новостей, номер ключа, пароль и папку выпуска.");
    process.exitCode = 1;
  });
