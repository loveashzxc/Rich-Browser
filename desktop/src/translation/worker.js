"use strict";
importScripts("/bergamot-translator.js");

let engine, service, models;
async function binary(path) {
  const response = await fetch(path, {credentials:"omit", cache:"no-store", redirect:"error"});
  if (!response.ok) throw new Error("Missing resource");
  return response.arrayBuffer();
}
async function initialize(route) {
  const wasmBinary = await binary("/bergamot.wasm");
  engine = await new Promise((resolve, reject) => {
    const module = loadBergamot({
      wasmBinary, INITIAL_MEMORY:41943040,
      print() {}, printErr() {}, onAbort() { reject(new Error("Engine stopped")); },
      async onRuntimeInitialized() { await Promise.resolve(); resolve(module); }
    });
  });
  service = new engine.BlockingService({cacheSize:0});
  models = [];
  for (const {source, target, files} of route) {
    const memory = async (kind, alignment = 64) => {
      const file = files.find(item => item.kind === kind);
      const data = await binary("/models/" + file.name);
      const allocated = new engine.AlignedMemory(data.byteLength, alignment);
      allocated.getByteArrayView().set(new Uint8Array(data));
      return allocated;
    };
    const config = {
      "beam-size":1, normalize:"1.0", "word-penalty":0, "max-length-break":128,
      "mini-batch-words":1024, workspace:128, "max-length-factor":"2.0",
      "skip-cost":true, "cpu-threads":0, quiet:true, "quiet-translation":true,
      "gemm-precision":"int8shiftAlphaAll", alignment:"soft"
    };
    const vocabulary = new engine.AlignedMemoryList();
    for (const kind of files.length === 3 ? ["vocab"] : ["srcvocab","trgvocab"]) {
      vocabulary.push_back(await memory(kind));
    }
    const settings = "\n" + Object.entries(config).map(([k,v]) => "            " + k + ": " + v + "\n").join("") + "            ";
    models.push(new engine.TranslationModel(source, target, settings,
      await memory("model",256), await memory("lex"), vocabulary, null));
  }
}
onmessage = async ({data:{route,texts}}) => {
  let inputs, options, responses;
  try {
    if (!engine) await initialize(route);
    inputs = new engine.VectorString();
    options = new engine.VectorResponseOptions();
    for (const text of texts) {
      inputs.push_back(text);
      options.push_back({qualityScores:false,alignment:false,html:false});
    }
    responses = models.length === 1
      ? service.translate(models[0], inputs, options)
      : service.translateViaPivoting(models[0], models[1], inputs, options);
    const output = [];
    for (let i = 0; i < responses.size(); i++) {
      const response = responses.get(i);
      output.push(response.getTranslatedText());
      response.delete?.();
    }
    postMessage(output);
  } catch {
    postMessage(null);
  } finally {
    for (const object of [responses, options, inputs]) {
      if (object && !object.isDeleted()) object.delete();
    }
  }
};
