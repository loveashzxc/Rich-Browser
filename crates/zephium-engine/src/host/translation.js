function (request) {
  "use strict";
  if (!/^https?:$/.test(location.protocol) || !document.body || window !== top) return null;
  // This global belongs only to our isolated world. The site can observe
  // changes to its own text nodes, but has no handle to the saved originals.
  const key = () => [...crypto.getRandomValues(new Uint32Array(4))].join("-");
  const state = globalThis.richLocalTranslation ??= {
    doc: key(), action: 0, originals: new Map(), queue: [],
    pending: [], job: "", from: "", to: "", changed: true
  };
  if (!state.watching) {
    state.watching = true;
    const dismiss = e => { if (e.isTrusted) state.action++; };
    addEventListener("pointerdown", dismiss, true);
    addEventListener("keydown", e => { if (e.key === "Escape") dismiss(e); }, true);
    addEventListener("pagehide", () => { state.restore(); state.doc = key(); });
    state.restore = () => {
      state.observer?.disconnect();
      for (const [node, {before, after}] of state.originals) {
        if (node.isConnected && node.ownerDocument === document && node.data === after) node.data = before;
      }
      state.originals.clear();
      state.job = state.from = state.to = "";
      state.queue = [];
      state.pending = [];
      state.changed = true;
    };
  }
  const encoder = new TextEncoder();
  const bytes = s => encoder.encode(s).length;
  const max = 16384;
  const eligible = node => {
    const el = node.parentElement;
    if (!el || !node.isConnected || node.ownerDocument !== document || !node.data.trim() ||
        el.isContentEditable || el.closest("input,textarea,select,option,button,form,script,style,noscript,template,code,pre,kbd,samp,var,svg,math,iframe,object,embed,[contenteditable],[role=textbox],[translate=no i],.notranslate,[hidden],[inert],[aria-hidden=true i]")) return false;
    return el.checkVisibility({opacityProperty:true,visibilityProperty:true}) ||
      (getComputedStyle(el).display === "contents" && !!el.parentElement?.checkVisibility({opacityProperty:true,visibilityProperty:true}));
  };
  // The longest visible texts, enough to tell the page's language.
  const sample = () => {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    const nodes = [];
    for (let n; nodes.length < 20000 && (n = walker.nextNode());) if (n.data.trim()) nodes.push(n);
    nodes.sort((a, b) => b.data.length - a.data.length);
    const texts = [];
    let left = 6000;
    for (const n of nodes.slice(0, 400)) {
      if (left <= 0) break;
      if (!eligible(n)) continue;
      const text = n.data.trim().slice(0, Math.min(left, 1500));
      left -= text.length;
      texts.push(text);
    }
    return texts;
  };
  if (request.op === "info") {
    const info = {doc:state.doc, job:state.job, from:state.from, to:state.to, action:state.action};
    if (state.job) return {...info, lang:state.from};
    if (state.address !== location.href || !(performance.now() - state.sampled < 1000)) {
      state.address = location.href;
      state.sampled = performance.now();
      state.texts = sample();
    }
    return {...info, texts:state.texts,
      lang:(document.documentElement.lang || document.body.lang || "").slice(0,40)};
  }
  if (request.doc !== state.doc) return null;
  if (request.op === "selection") {
    const s = getSelection();
    if (!s || s.isCollapsed || s.rangeCount !== 1) return null;
    const range = s.getRangeAt(0);
    const root = range.commonAncestorContainer;
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
    let text = "";
    for (let n = root.nodeType === Node.TEXT_NODE ? root : walker.nextNode(); n; n = walker.nextNode()) {
      if (!range.intersectsNode(n) || !eligible(n)) continue;
      text += n.data.slice(n === range.startContainer ? range.startOffset : 0,
        n === range.endContainer ? range.endOffset : undefined);
      if (text.length > max) return null;
    }
    const rect = range.getBoundingClientRect();
    return text.trim() && bytes(text) <= max ? {
      texts:[text], left:rect.left, top:rect.top, bottom:rect.bottom, scale:devicePixelRatio
    } : null;
  }
  if (request.op === "begin") {
    state.restore();
    state.job = request.job;
    state.from = request.from;
    state.to = request.to;
    state.observer = new MutationObserver(() => { state.changed = true; });
    state.observer.observe(document.body, {subtree:true, childList:true, characterData:true, attributes:true,
      attributeFilter:["hidden","style","class","aria-hidden","translate","contenteditable"]});
  }
  if (!state.job || state.job !== request.job) return null;
  if (request.op === "restore") { state.restore(); return true; }
  if (request.op === "apply") {
    if (state.pending.length !== request.texts.length || request.batch !== state.batch) return null;
    state.pending.forEach(({entry, part}, i) => {
      const t = request.texts[i];
      entry.output += part.match(/^\s*/)[0] + (t.trim() || part.trim()) + part.match(/\s*$/)[0];
      if (entry.rest) return;
      const {node, before, output} = entry;
      if (node.data === before && eligible(node)) {
        state.originals.set(node, {before, after:output});
        node.data = output;
      }
    });
    state.pending = [];
    return true;
  }
  if (request.op === "resume") {
    state.pending = [];
    state.queue = [];
    state.changed = true;
  } else if (request.op !== "next" && request.op !== "begin") return null;
  if (state.pending.length) return null;
  if (!state.queue.length && state.changed) {
    state.changed = false;
    for (const [n, old] of state.originals) {
      if (!n.isConnected || n.data !== old.after) state.originals.delete(n);
    }
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    const visible = [], below = [];
    for (let n; (n = walker.nextNode());) {
      if (state.originals.has(n) || !eligible(n)) continue;
      const r = n.parentElement.getBoundingClientRect();
      (r.bottom > 0 && r.top < innerHeight ? visible : below).push(n);
    }
    state.queue = visible.concat(below).reverse();
  }
  let remaining = max;
  while (state.queue.length && state.pending.length < 128) {
    let entry = state.queue.pop();
    if (entry.nodeType) {
      if (!eligible(entry) || state.originals.has(entry)) continue;
      entry = {node:entry, before:entry.data, rest:entry.data, output:""};
    }
    let part = entry.rest.slice(0, max);
    if (bytes(part) > max || part.length < entry.rest.length) {
      const limit = 4096;
      const split = part.lastIndexOf(" ", limit);
      part = part.slice(0, split > 0 ? split + 1 : limit);
      if (/[\uD800-\uDBFF]$/.test(part)) part = part.slice(0,-1);
    }
    if (bytes(part) > remaining) { state.queue.push(entry); break; }
    remaining -= bytes(part);
    entry.rest = entry.rest.slice(part.length);
    state.pending.push({entry,part});
    if (entry.rest) { state.queue.push(entry); break; }
  }
  state.batch = key();
  return {batch:state.batch,texts:state.pending.map(x => x.part),more:!!state.queue.length};
}
