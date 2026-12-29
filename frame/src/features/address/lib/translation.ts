import { commands } from "$shared/ipc/bindings";

export interface Info {
  doc: string;
  lang: string;
  job: string;
  from: string;
  to: string;
  action: number;
  selected: number;
}
export interface Catalog {
  sources: string[];
  targets: string[];
}
export interface Anchor {
  left: number;
  top: number;
  bottom: number;
  scale: number;
}
export function language(tag: string) {
  const lower = tag.trim().toLowerCase().replaceAll("_", "-");
  if (lower === "zh" || lower.startsWith("zh-"))
    return /^zh-(?:hant|tw|hk|mo)\b/u.test(lower) ? "zh-Hant" : "zh-Hans";
  return lower.split("-")[0] ?? "";
}

export async function call<T>(op: string, values: Record<string, unknown> = {}): Promise<T | null> {
  try {
    const reply = await commands.translate(JSON.stringify({ ...values, op }));
    return reply === null ? null : (JSON.parse(reply) as T);
  } catch {
    return null;
  }
}

export function preference(profile: string | undefined, key: string, value?: boolean) {
  if (!profile) return false;
  const name = "rich.translation." + profile + "." + key;
  try {
    if (value === true) localStorage.setItem(name, "1");
    if (value === false) localStorage.removeItem(name);
    return localStorage.getItem(name) === "1";
  } catch {
    return false;
  }
}

export function place(
  anchor: Anchor | null,
  icon: DOMRect,
  box: DOMRect,
  stage: DOMRect | undefined,
) {
  const width = window.innerWidth,
    height = window.innerHeight;
  const scale = (anchor?.scale ?? devicePixelRatio) / devicePixelRatio;
  const x = anchor ? (stage?.left ?? 0) + anchor.left * scale : icon.right - box.width;
  let y = icon.bottom + 8;
  if (anchor) {
    const base = stage?.top ?? y;
    y = base + anchor.bottom * scale + 10;
    if (y + box.height > height - 12) y = base + anchor.top * scale - box.height - 10;
  }
  return {
    x: Math.max(10, Math.min(x, width - box.width - 10)),
    y: Math.max(icon.bottom + 5, Math.min(y, height - box.height - 12)),
  };
}
