"use strict";
const worker = new Worker("/worker.js");
const channel = window.chrome.webview;
channel.addEventListener("message", event => worker.postMessage(event.data));
worker.onmessage = event => channel.postMessage(JSON.stringify(event.data));
worker.onerror = () => channel.postMessage("null");
channel.postMessage("ready");
