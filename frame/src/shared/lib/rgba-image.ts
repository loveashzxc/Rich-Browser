const SIDE = 32;
const RGBA_BYTES = SIDE * SIDE * 4;
const BASE64_BYTES = 5_464;

/** The one picture native sends this surface: a 32×32 RGBA raster as base64,
 *  decoded elsewhere and only painted here. Null for anything else. */
export function rgbaImage(value: string | null): ImageData | null {
  if (value?.length !== BASE64_BYTES || typeof ImageData === "undefined") return null;
  try {
    const raw = atob(value);
    if (raw.length !== RGBA_BYTES) return null;
    const bytes = new Uint8ClampedArray(new ArrayBuffer(RGBA_BYTES));
    for (let index = 0; index < raw.length; index += 1) bytes[index] = raw.charCodeAt(index);
    return new ImageData(bytes, SIDE, SIDE);
  } catch {
    return null;
  }
}
