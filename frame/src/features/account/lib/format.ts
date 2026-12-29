/** How the account writes times, sizes and the strength of a password. */
import { getLocale } from "$shared/i18n/runtime";

export function when(seconds: number): string {
  const at = new Date(seconds * 1000);
  const today = new Date().toDateString() === at.toDateString();
  return new Intl.DateTimeFormat(
    getLocale() as string,
    today
      ? { timeStyle: "short" }
      : // A date field cannot be asked for together with timeStyle: it throws.
        { day: "numeric", month: "long", hour: "numeric", minute: "2-digit" },
  ).format(at);
}

export function size(bytes: number): string {
  const unit = bytes < 1_000_000 ? "kilobyte" : "megabyte";
  return new Intl.NumberFormat(getLocale() as string, {
    style: "unit",
    unit,
    maximumFractionDigits: unit === "kilobyte" ? 0 : 1,
  }).format(bytes / (unit === "kilobyte" ? 1_000 : 1_000_000));
}

export const MIN_PASSWORD = 10;

/** 0 nothing, 0.25 too short, 0.6 good enough, 1 strong. */
export function strength(password: string): 0 | 0.25 | 0.6 | 1 {
  const length = [...password].length;
  if (length === 0) return 0;
  if (length < MIN_PASSWORD) return 0.25;
  const kinds = [/\p{Ll}/u, /\p{Lu}/u, /\d/u, /[^\p{L}\d]/u].filter((kind) =>
    kind.test(password),
  ).length;
  return length >= 16 || (kinds > 2 && length >= 12) ? 1 : 0.6;
}
