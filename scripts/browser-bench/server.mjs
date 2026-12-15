// Thirty different pages, each on a loopback address of its own, so that no
// browser can treat them as one site. Every request and every word from a page
// is written down; nothing is served to, or listened for from, another machine.
//
//   node server.mjs --log FILE --ready FILE [--port 8741]
import { appendFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { pathToFileURL } from "node:url";

export const PAGES = 30;
/** 127.0.0.1 is left alone: other local tools live there. */
export const hostOf = (page) => `127.0.0.${page + 1}`;

/** The same numbers every time, so that both browsers get the same pages. */
function random(seed) {
  let state = (seed * 2654435761) >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const SYLLABLES = "ra me to li no sa ve ku di por tan el mi go be lu chi fa ne ro".split(" ");

/** What sets the pages apart: an article, a table, a board, a picture, a feed. */
const KINDS = ["article", "table", "board", "picture", "feed"];

export function pageHtml(page) {
  const next = random(page);
  const pick = (from, to) => from + Math.floor(next() * (to - from + 1));
  const word = () => Array.from({ length: pick(2, 4) }, () => SYLLABLES[pick(0, 19)]).join("");
  const words = (count) => Array.from({ length: count }, word).join(" ");
  const kind = KINDS[(page - 1) % KINDS.length];
  const hue = (page * 47) % 360;
  const blocks = {
    article: () =>
      Array.from({ length: pick(40, 70) }, (_, at) =>
        at % 6 ? `<p>${words(pick(40, 90))}.</p>` : `<h2>${words(4)}</h2>`,
      ).join(""),
    table: () =>
      `<table>${Array.from(
        { length: pick(150, 260) },
        () =>
          `<tr>${Array.from({ length: 8 }, () => `<td>${pick(0, 99999)}</td>`).join("")}</tr>`,
      ).join("")}</table>`,
    board: () =>
      `<div class="grid">${Array.from(
        { length: pick(120, 200) },
        () => `<section><h3>${words(2)}</h3><p>${words(pick(8, 24))}</p></section>`,
      ).join("")}</div>`,
    picture: () =>
      `${Array.from({ length: pick(3, 6) }, () => '<canvas width="960" height="540"></canvas>').join("")}<p>${words(300)}</p>`,
    feed: () =>
      `<ul>${Array.from(
        { length: pick(200, 320) },
        () =>
          `<li><svg width="40" height="40"><circle cx="20" cy="20" r="${pick(6, 18)}" fill="hsl(${pick(0, 359)} 60% 50%)"/></svg><b>${words(3)}</b> ${words(pick(10, 24))}</li>`,
      ).join("")}</ul>`,
  };
  // The data a page of its kind would keep around, 2 to 8 MiB of it.
  const kept = pick(2, 8);
  return `<!doctype html><html lang="en"><meta charset="utf-8"><title>Page ${page} ${kind}</title>
<link rel="icon" href="data:,">
<style>body{font:15px/1.5 system-ui;margin:24px auto;max-width:1000px;background:hsl(${hue} 30% 97%);color:#222}
h1{color:hsl(${hue} 60% 35%)}table{border-collapse:collapse}td{border:1px solid #ccc;padding:3px 9px}
.grid{display:grid;grid-template-columns:repeat(4,1fr);gap:12px}section,li{background:#fff;border-radius:8px;padding:10px;box-shadow:0 1px 4px #0002}
ul{list-style:none;padding:0}li{margin:8px 0}canvas{width:100%;border-radius:8px}</style>
<h1>Page ${page}: ${words(3)}</h1>${blocks[kind]()}
<script>
const kept=new Float64Array(${kept}*131072);for(let i=0;i<kept.length;i++)kept[i]=Math.sin(i*${page});window.kept=kept;
for(const c of document.querySelectorAll("canvas")){const x=c.getContext("2d");for(let i=0;i<900;i++){x.fillStyle="hsl("+(${hue}+i%90)+" 60% "+(30+i%50)+"%)";x.fillRect((i*97)%960,(i*61)%540,70,44)}}
const say=event=>fetch("/said?event="+event+"&run="+encodeURIComponent(new URLSearchParams(location.search).get("run")||""),{method:"POST",keepalive:true}).catch(()=>{});
addEventListener("load",()=>{say("load");requestAnimationFrame(()=>requestAnimationFrame(()=>say("painted")))});
</script></html>`;
}

const RUN = /^[a-z0-9-]{1,64}$/;

/** Starts all thirty or none. `write` receives one record a request. */
export async function serve({ port, write }) {
  const servers = [];
  const close = () =>
    Promise.all(
      servers.map(
        (server) =>
          new Promise((done) => {
            server.close(done);
            server.closeAllConnections();
          }),
      ),
    );
  try {
    for (let page = 1; page <= PAGES; page += 1) {
      const host = hostOf(page);
      const html = Buffer.from(pageHtml(page));
      const server = createServer((request, response) => {
        const url = URL.parse(request.url ?? "", `http://${host}`);
        const run = url?.searchParams.get("run") ?? "";
        const event = url?.searchParams.get("event") ?? "";
        const bound = server.address()?.port;
        let status = 404;
        // Only this very address, spelled as it is: a name that was made to
        // lead here is not one of these pages.
        if (!url || request.headers.host !== `${host}:${bound}`) status = 421;
        else if (run !== "" && !RUN.test(run)) status = 400;
        else if (request.method === "GET" && url.pathname === "/") status = 200;
        else if (
          request.method === "POST" &&
          url.pathname === "/said" &&
          ["load", "painted"].includes(event)
        )
          status = 204;
        request.resume();
        write({
          at: new Date().toISOString(),
          page,
          run: RUN.test(run) ? run : "",
          event: status === 204 ? event : status === 200 ? "request" : "refused",
          status,
        });
        response.writeHead(status, {
          "cache-control": "no-store",
          "content-type": "text/html; charset=utf-8",
          "x-content-type-options": "nosniff",
        });
        response.end(status === 200 ? html : undefined);
      });
      servers.push(server);
      await new Promise((done, failed) => {
        server.once("error", failed);
        server.listen({ host, port, exclusive: true }, done);
      });
    }
  } catch (error) {
    await close().catch(() => {});
    throw error;
  }
  return { port: servers[0].address().port, servers, close };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const option = (name, fallback) => {
    const at = process.argv.indexOf(`--${name}`);
    return at < 0 ? fallback : process.argv[at + 1];
  };
  const log = option("log");
  const ready = option("ready");
  const port = Number(option("port", "8741"));
  if (!log || !ready || !Number.isInteger(port) || port < 1024 || port > 65535) {
    console.error("usage: node server.mjs --log FILE --ready FILE [--port 8741]");
    process.exit(2);
  }
  const running = await serve({
    port,
    write: (record) => appendFileSync(log, `${JSON.stringify(record)}\n`),
  });
  writeFileSync(ready, JSON.stringify({ pid: process.pid, port: running.port }));
}
