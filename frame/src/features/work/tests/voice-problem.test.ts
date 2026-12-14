import { expect, test } from "vitest";
import type { VoiceFaultV1 } from "$shared/ipc/bindings";
import { voiceProblem } from "../lib/voice-problem";

test("historical account errors require a new provider and cannot retry a take", () => {
  const cases: [VoiceFaultV1, string, string | null][] = [
    ["plan_required", "Choose a different provider", "settings"],
    ["billing_review", "Choose a different provider", "settings"],
    ["free_usage_paused", "Choose a different provider", "settings"],
    ["hosted_paused", "Choose a different provider", "settings"],
    ["daily_limit", "Choose a different provider", "settings"],
    ["invalid_audio", "Couldn’t read that recording. Try again.", "retry"],
    ["unsupported_audio", "That recording’s format isn’t supported.", "retry"],
    ["audio_too_long", "Recordings can be up to 4 minutes.", "retry"],
  ];
  for (const [fault, message, remedy] of cases) {
    const problem = voiceProblem(fault, "zephium");
    expect(problem.message, fault).toContain(message);
    expect(problem.remedy, fault).toBe(remedy);
  }
});

test("credit errors lead to model settings", () => {
  expect(voiceProblem("out_of_credit", "zephium").remedy).toBe("settings");
  expect(voiceProblem("out_of_credit", "open_ai").remedy).toBe("settings");
});
