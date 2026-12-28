import { releaseKeys } from "./update-keys.mjs";

try {
  releaseKeys();
} catch {
  console.error("Сборка остановлена. Укажите два разных открытых ключа Ed25519 в desktop/src/updates/keys.json.");
  process.exitCode = 1;
}
