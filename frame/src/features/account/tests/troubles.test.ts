import { describe, expect, it } from "vitest";
import * as m from "$shared/i18n/messages";
import { say } from "../lib/troubles";

describe("say", () => {
  it("tells a refused sign-in from any other failure", () => {
    expect(say("cancelled")).toBe(m.account_cancelled());
    expect(say("failed")).toBe(m.account_failed());
    expect(say("cancelled")).not.toBe(say("failed"));
  });
});
