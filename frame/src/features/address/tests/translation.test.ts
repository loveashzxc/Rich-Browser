import { describe, expect, it, vi } from "vitest";
import { language, preference } from "../lib/translation";

describe("local translation", () => {
  it.each([
    ["de-AT", "de"],
    ["en-GB", "en"],
    ["pt-BR", "pt"],
    ["zh-TW", "zh-Hant"],
    ["zh_Hant_HK", "zh-Hant"],
    ["zh-CN", "zh-Hans"],
    ["", ""],
  ])("matches the page tag %s to the model language", (tag, code) => {
    expect(language(tag)).toBe(code);
  });

  it("does not read or write site preferences for a private window", () => {
    const store = { getItem: vi.fn(), setItem: vi.fn(), removeItem: vi.fn() };
    vi.stubGlobal("localStorage", store);
    try {
      expect(preference(undefined, "always.de", true)).toBe(false);
      expect(preference(undefined, "never.example.org", false)).toBe(false);
      expect(preference(undefined, "never.example.org")).toBe(false);
      expect(store.getItem).not.toHaveBeenCalled();
      expect(store.setItem).not.toHaveBeenCalled();
      expect(store.removeItem).not.toHaveBeenCalled();
      preference("profile", "always.de", true);
      expect(store.setItem).toHaveBeenCalledWith("rich.translation.profile.always.de", "1");
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
