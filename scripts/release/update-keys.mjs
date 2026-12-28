import { createPublicKey, generateKeyPairSync } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { emitKeypressEvents } from "node:readline";
import { pathToFileURL } from "node:url";
import { isAbsolute, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const path = new URL("../../desktop/src/updates/keys.json", import.meta.url);

export function releaseKeys(keys = JSON.parse(readFileSync(path, "utf8"))) {
  if (!Array.isArray(keys) || keys.length !== 2 || keys[0] === keys[1]) throw Error("Need two keys");
  return keys.map((raw) => {
    if (typeof raw !== "string") throw Error("Missing public key");
    const bytes = Buffer.from(raw, "base64");
    if (bytes.length !== 32 || !bytes.some(Boolean) || bytes.toString("base64") !== raw)
      throw Error("Invalid Ed25519 public key");
    return createPublicKey({ format: "jwk", key: { kty: "OKP", crv: "Ed25519", x: bytes.toString("base64url") } });
  });
}

// Read only from a real terminal. The password never becomes an argument or a line of history.
export function password(prompt) {
  const input = process.stdin;
  if (!input.isTTY || !process.stderr.isTTY) throw Error("Use an interactive terminal");
  process.stderr.write(prompt);
  emitKeypressEvents(input);
  const old = input.isRaw;
  return new Promise((ok, no) => {
    const chars = [];
    function close(error) {
      input.removeListener("keypress", key);
      input.removeListener("end", stop);
      input.setRawMode(old);
      input.pause();
      process.stderr.write("\n");
      if (error) no(Error("Cancelled"));
      else ok(Buffer.from(chars.join("")));
      chars.fill("");
    }
    function stop() { close(true); }
    function key(s, k) {
      if (k?.ctrl && ["c", "d"].includes(k.name)) return stop();
      if (k?.name === "return" || k?.name === "enter") return close(false);
      if (k?.name === "backspace") chars.pop();
      else if (!k?.ctrl && !k?.meta && s && !/\p{Cc}/u.test(s) && chars.length < 1024) chars.push(s);
    }
    input.setRawMode(true);
    input.on("keypress", key);
    input.once("end", stop);
    input.resume();
  });
}

export function encryptedPair(phrase) {
  if (phrase.length < 12) throw Error("Use at least 12 bytes for the password");
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  return {
    encrypted: privateKey.export({ format: "pem", type: "pkcs8", cipher: "aes-256-cbc", passphrase: phrase }),
    public: Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url").toString("base64"),
  };
}

async function main() {
  const names = process.argv.slice(2);
  if (names.length !== 2 || names.some((n) => !isAbsolute(n))) throw Error("Use two absolute paths");
  const root = fileURLToPath(new URL("../../", import.meta.url));
  for (const n of names) {
    const r = relative(root, resolve(n));
    if (!isAbsolute(r) && !r.startsWith("..")) throw Error("Choose paths outside the repository");
  }
  if (resolve(names[0]).toLowerCase() === resolve(names[1]).toLowerCase()) throw Error("Use separate paths");
  for (const [i, name] of names.entries()) {
    const secret = await password("Пароль для ключа " + (i + 1) + " (ввод скрыт) ");
    let again;
    try {
      again = await password("Повторите пароль ");
      if (!secret.equals(again)) throw Error("Passwords differ");
      const pair = encryptedPair(secret);
      writeFileSync(name, pair.encrypted, { mode: 0o600, flag: "wx" });
      console.log("Открытый ключ " + (i + 1) + "  " + pair.public);
    } finally { secret.fill(0); again?.fill(0); }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href)
  main().catch(() => {
    console.error("Не удалось создать ключи. Проверьте два новых пути вне проекта, права записи и пароли.");
    process.exitCode = 1;
  });
