import { preferences } from "$domain/preferences";
import { tabs } from "$domain/tabs";
import { scene } from "$shared/sky";

// Only a failed local display is session state. The choice stays in Rust.
let failed = $state("");
export function newTabImage() {
  const choice = preferences.value("ui.newtab-background");
  if (choice === "sky") return null;
  if (choice !== "image") {
    // A ready-made picture. One made for the other theme waits for it.
    const [name, only] = choice.split("-");
    const theme = scene() === "day" ? "light" : "dark";
    const digest = `${name}-${theme}`;
    if ((only && only !== theme) || failed === digest) return null;
    return { ready: true, profile: "", digest, key: digest };
  }
  const digest = preferences.value("ui.newtab-image");
  const profile = tabs.profile()?.id;
  if (!profile || !/^[0-9a-f]{64}$/u.test(digest)) return null;
  const key = `${profile}/${digest}`;
  return failed === key ? null : { ready: false, profile, digest, key };
}
export function imageFailed(key: string) {
  failed = key;
}
export function retryImage() {
  failed = "";
}
