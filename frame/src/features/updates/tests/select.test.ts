import { describe, expect, it } from "vitest";
import { selectNotices, type NoticeFacts } from "../lib/select";

const facts = (overrides: Partial<NoticeFacts> = {}): NoticeFacts => ({
  version: "1.0.1",
  securityDismissed: "",
  advisories: [],
  sessionSetAside: false,
  cleanupDismissed: false,
  restart: null,
  restarting: false,
  ...overrides,
});
const behind = [{ kind: "update_recommended", update_target: "operating_system" }] as const;

describe("update notices", () => {
  it("asks for the restart the runtime waits on, in every build, and never as a card", () => {
    const restart = { kind: "restart", reason: "runtime_update", pending: false };
    expect(selectNotices(facts({ restart: "runtime_update" }))).toEqual({
      pill: restart,
      card: null,
    });
    expect(selectNotices(facts({ restart: "profile" })).pill).toEqual({
      ...restart,
      reason: "profile",
    });
    expect(selectNotices(facts({ restart: "runtime_update", restarting: true })).pill).toEqual({
      ...restart,
      pending: true,
    });
  });

  it("is quiet when there is nothing to say", () => {
    expect(selectNotices(facts())).toEqual({ pill: null, card: null });
  });

  it("keeps OS and WebView2 security advisories without a browser updater", () => {
    expect(selectNotices(facts({ advisories: behind })).card).toEqual({
      kind: "security",
      target: "operating_system",
    });
    expect(
      selectNotices(
        facts({ advisories: [{ kind: "update_recommended", update_target: "browser_runtime" }] }),
      ).card,
    ).toEqual({ kind: "security", target: "browser_runtime" });
  });

  it("keeps internal review notices away from people", () => {
    expect(
      selectNotices(
        facts({
          advisories: [
            { kind: "review_overdue", update_target: "zephium" },
            { kind: "unreviewed_runtime", update_target: "operating_system" },
            { kind: "update_recommended", update_target: "zephium" },
          ],
        }),
      ).card,
    ).toBeNull();
  });

  it("brings a dismissed security notice back only with a newer Rich Browser", () => {
    const at = (securityDismissed: string | null) =>
      selectNotices(facts({ advisories: behind, securityDismissed })).card?.kind ?? null;
    expect(at("1.0.1")).toBeNull();
    expect(at("1.0.1-beta.3")).toBe("security");
    expect(at("1.0.0")).toBe("security");
    expect(at("1.1.0")).toBeNull();
    expect(at(null)).toBeNull();
    expect(selectNotices(facts({ advisories: behind, version: "dev" })).card?.kind).toBe(
      "security",
    );
    expect(
      selectNotices(facts({ advisories: behind, version: "dev", securityDismissed: "dev" })).card,
    ).toBeNull();
  });

  it("says first, in any build, that the last tabs could not be reopened", () => {
    expect(selectNotices(facts({ sessionSetAside: true, advisories: behind })).card).toEqual({
      kind: "session",
    });
    expect(selectNotices(facts({ sessionSetAside: true })).card).toEqual({ kind: "session" });
  });

  it("says, in any build, that old data waits for a restart, until dismissed this launch", () => {
    const cleanup = [{ kind: "cleanup_overdue", update_target: "operating_system" }] as const;
    expect(selectNotices(facts({ advisories: [...behind, ...cleanup] })).card).toEqual({
      kind: "cleanup",
    });
    expect(selectNotices(facts({ advisories: cleanup })).card).toEqual({ kind: "cleanup" });
    expect(selectNotices(facts({ sessionSetAside: true, advisories: cleanup })).card).toEqual({
      kind: "session",
    });
    expect(selectNotices(facts({ advisories: cleanup, cleanupDismissed: true })).card).toBeNull();
  });
});
