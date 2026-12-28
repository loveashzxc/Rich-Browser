import assert from "node:assert/strict";
import { randomBytes, verify } from "node:crypto";
import { mkdtempSync, unlinkSync, rmdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { encryptedPair, releaseKeys } from "./update-keys.mjs";
import { seal } from "./sign-update.mjs";

test("empty, duplicate and incomplete release slots block packaging", () => {
  const key = Buffer.alloc(32, 1).toString("base64");
  for (const bad of [[key,key], [null,null], [key], [key,null], [key,""], [key,Buffer.alloc(32).toString("base64")]]) {
    assert.throws(() => releaseKeys(bad));
  }
});

test("in-memory keys sign only the matching release and slot", async (t) => {
  const folder = mkdtempSync(join(tmpdir(), "rich-test-"));
  const file = join(folder, "RichBrowser-Setup-1.10.0-unsigned.exe");
  writeFileSync(file, "abc", { flag: "wx" });
  t.after(() => { unlinkSync(file); rmdirSync(folder); });
  const phrase = randomBytes(32);
  const pairs = [encryptedPair(phrase), encryptedPair(phrase)];
  const keys = releaseKeys(pairs.map((k) => k.public));
  const notes = { ru: ["Тест"], en: ["Test"] };
  for (const slot of [1,2]) {
    const input = { file, version: "1.10.0", notes, slot, encrypted: pairs[slot-1].encrypted, phrase, keys };
    const wire = JSON.parse(await seal(input));
    const bytes = Buffer.from(wire.payload,"base64");
    const payload = JSON.parse(bytes);
    assert.equal(payload.size, 3);
    assert.equal(payload.sha256,"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert.equal(wire.key,slot);
    const signed = Buffer.concat([Buffer.from("rich-update-v1\0"), bytes]);
    const sig = Buffer.from(wire.signature,"base64");
    assert.ok(verify(null, signed, keys[slot-1], sig));
    signed[0] ^= 1;
    assert.ok(!verify(null, signed, keys[slot-1], sig));
    for (const change of [{slot:3-slot},{phrase:randomBytes(32)},{version:"1.11.0"},{notes:{...notes,url:"x"}}]) {
      await assert.rejects(seal({...input,...change}));
    }
  }
});
