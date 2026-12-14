import { expect, test, vi } from "vitest";
import type { NoteSummary } from "$domain/notes";
import { sections } from "../lib/sections";
import { rowDate } from "../lib/format";
import * as m from "$shared/i18n/messages";

// Its own file, so its own worker: deleting TZ on Windows does not bring the
// system zone back, and no other test may run under the one set here.
test("notes use local calendar boundaries across daylight saving changes", () => {
  const system = Intl.DateTimeFormat().resolvedOptions().timeZone;
  vi.stubEnv("TZ", "Europe/Paris");
  try {
    const today = new Date(2026, 9, 26, 12).getTime();
    const yesterday = new Date(2026, 9, 25, 0, 30).getTime();
    expect(sections([note("early", yesterday)], today, false)[0]?.id).toBe("yesterday");
    expect(rowDate(yesterday, today)).toBe(m.note_yesterday());
    const spring = new Date(2026, 2, 30, 12).getTime();
    const beforeYesterday = new Date(2026, 2, 28, 23, 30).getTime();
    expect(sections([note("late", beforeYesterday)], spring, false)[0]?.id).toBe("week");
    expect(rowDate(beforeYesterday, spring)).not.toBe(m.note_yesterday());
  } finally {
    vi.stubEnv("TZ", system);
    vi.unstubAllEnvs();
  }
});

function note(id: string, modified: number): NoteSummary {
  return {
    id,
    revision: "0".repeat(32),
    title: id,
    preview: "",
    pinned: false,
    trashed: false,
    editable: true,
    created_at: String(modified),
    modified_at: String(modified),
    path: `${id}.md`,
  };
}
