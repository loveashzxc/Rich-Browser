import assert from "node:assert/strict";
import { request } from "node:http";
import { networkInterfaces } from "node:os";
import { test } from "node:test";
import { hostOf, pageHtml, PAGES, serve } from "./server.mjs";

const PORT = 18741;

function ask(host, path, { method = "GET", name = `${host}:${PORT}` } = {}) {
  return new Promise((done, failed) => {
    const sent = request({ host, port: PORT, path, method, headers: { host: name } }, (reply) => {
      let body = "";
      reply.on("data", (part) => (body += part));
      reply.on("end", () => done({ status: reply.statusCode, body }));
    });
    sent.on("error", failed);
    sent.end();
  });
}

test("thirty pages differ, stay the same between runs and have an address each", () => {
  const pages = Array.from({ length: PAGES }, (_, at) => pageHtml(at + 1));
  assert.equal(new Set(pages).size, PAGES);
  assert.equal(new Set(pages.map((_, at) => hostOf(at + 1))).size, PAGES);
  assert.equal(pageHtml(7), pages[6]);
  for (const page of pages) assert.doesNotMatch(page, /https?:\/\//u);
});

test("it answers on loopback only, writes everything down and refuses the rest", async () => {
  const log = [];
  const running = await serve({ port: PORT, write: (record) => log.push(record) });
  try {
    for (const server of running.servers) assert.match(server.address().address, /^127\.0\.0\./u);
    for (let page = 1; page <= PAGES; page += 1) {
      const reply = await ask(hostOf(page), "/?run=one");
      assert.equal(reply.status, 200);
      assert.match(reply.body, new RegExp(`<title>Page ${page} `, "u"));
    }
    assert.equal(log.filter((entry) => entry.event === "request" && entry.run === "one").length, 30);
    assert.equal((await ask(hostOf(3), "/said?event=load&run=one", { method: "POST" })).status, 204);
    assert.deepEqual([log.at(-1).page, log.at(-1).event, log.at(-1).run], [3, "load", "one"]);

    assert.equal((await ask(hostOf(3), "/", { name: "evil.test" })).status, 421);
    assert.equal((await ask(hostOf(3), "/?run=../x")).status, 400);
    assert.equal((await ask(hostOf(3), "/other")).status, 404);
    assert.equal((await ask(hostOf(3), "/said?event=x&run=one", { method: "POST" })).status, 404);
    assert.equal(log.at(-1).event, "refused");

    const outside = Object.values(networkInterfaces())
      .flat()
      .filter((entry) => entry.family === "IPv4" && !entry.internal);
    for (const { address } of outside)
      await assert.rejects(ask(address, "/"), `${address} must not answer`);
    await assert.rejects(serve({ port: PORT, write: () => {} }), /EADDRINUSE/u);
    // The refused second start left the first one whole.
    assert.equal((await ask(hostOf(30), "/")).status, 200);
  } finally {
    await running.close();
  }
  await assert.rejects(ask(hostOf(1), "/"));
});
