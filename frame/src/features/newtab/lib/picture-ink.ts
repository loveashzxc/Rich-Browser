import { lumaUrl } from "$domain/resources";
import { UNREAD, type Ink } from "./ink";

type Box = { x: number; y: number; width: number; height: number };
export type Scene = {
  width: number;
  height: number;
  mark: Box;
  caption: Box;
  /** The veil or dim laid over the picture. */
  cover: { color: string; alpha: number } | null;
  wash: {
    colors: readonly string[];
    points: readonly (readonly [number, number])[];
    alpha: number;
  };
};

const luminance = (r: number, g: number, b: number) => {
  const [x, y, z] = [r, g, b].map((v) => {
    const s = v / 255;
    return s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * x! + 0.7152 * y! + 0.0722 * z!;
};

/** The ink that reads better against these RGBA pixels, both ways round. */
function chooseInk(mark: ArrayLike<number>, caption: ArrayLike<number>): Ink {
  const worst = (ink: number, pixels: ArrayLike<number>) => {
    let low = 21;
    for (let i = 0; i < pixels.length; i += 4) {
      const under = luminance(pixels[i]!, pixels[i + 1]!, pixels[i + 2]!);
      low = Math.min(low, (Math.max(ink, under) + 0.05) / (Math.min(ink, under) + 0.05));
    }
    return low;
  };
  const read = (tone: "light" | "dark", ink: number) => {
    const found = { tone, mark: worst(ink, mark), caption: worst(ink, caption) };
    const score = Math.min(found.mark / 3, found.caption / 4.5);
    return { ...found, score };
  };
  const light = read("light", luminance(245, 245, 247));
  const dark = read("dark", luminance(24, 24, 27));
  const { score, ...best } = dark.score > light.score ? dark : light;
  return { ...best, shadow: score < 1 };
}

let kept: { key: string; image: HTMLImageElement | null | undefined; load: Promise<void> };

/** One copy for each picture, however many times the page is opened. */
export function pictureCopy(profile: string, digest: string) {
  const key = `${profile}/${digest}`;
  if (kept?.key !== key) {
    const entry = { key, image: undefined, load: Promise.resolve() } as typeof kept;
    const url = lumaUrl(profile, digest);
    entry.load = new Promise<void>((done) => {
      if (!url) return done();
      const image = new Image();
      image.crossOrigin = "anonymous";
      image.onload = () => {
        entry.image = image;
        done();
      };
      image.onerror = () => done();
      image.src = url;
    }).then(() => {
      entry.image ??= null;
    });
    kept = entry;
  }
  return kept;
}

export function readInk(image: HTMLImageElement | null, scene: Scene): Ink {
  if (!image) return UNREAD;
  try {
    const canvas = document.createElement("canvas");
    const scale = 160 / scene.width;
    canvas.width = 160;
    canvas.height = Math.max(1, Math.round(scene.height * scale));
    const { width, height } = canvas;
    const context = canvas.getContext("2d", { willReadFrequently: true });
    if (!context) return UNREAD;
    // object-fit: cover, centred, like the picture on the page.
    const cover = Math.max(width / image.naturalWidth, height / image.naturalHeight);
    const [w, h] = [image.naturalWidth * cover, image.naturalHeight * cover];
    context.drawImage(image, (width - w) / 2, (height - h) / 2, w, h);
    if (scene.cover) {
      context.fillStyle = scene.cover.color;
      context.globalAlpha = scene.cover.alpha;
      context.fillRect(0, 0, width, height);
    }
    // The Studio colour lies over the picture too, first point on top.
    const { colors, points, alpha } = scene.wash;
    for (let i = colors.length - 1; i >= 0; i--) {
      const [x, y] = points[i] ?? [50, 50];
      context.save();
      context.globalAlpha = alpha;
      context.translate((x / 100) * width, (y / 100) * height);
      context.scale(0.66 * width, 1.05 * height);
      const light = context.createRadialGradient(0, 0, 0, 0, 0, 1);
      light.addColorStop(0, colors[i]!);
      light.addColorStop(1, `${colors[i]!}00`);
      context.fillStyle = light;
      context.fillRect(-10, -10, 20, 20);
      context.restore();
    }
    const under = (box: Box) =>
      context.getImageData(
        Math.max(0, Math.floor(box.x * scale)),
        Math.max(0, Math.floor(box.y * scale)),
        Math.max(1, Math.ceil(box.width * scale)),
        Math.max(1, Math.ceil(box.height * scale)),
      ).data;
    return chooseInk(under(scene.mark), under(scene.caption));
  } catch {
    // A copy the canvas may not read: keep the readable fallback.
    return UNREAD;
  }
}
