import { describe, expect, it } from "vitest";
import { presentError } from "../errorMessages.ts";

describe("presentError", () => {
  it("maps unauthorized and auth to open-settings recovery", () => {
    for (const code of ["unauthorized", "auth"] as const) {
      const presented = presentError(code, "401 invalid api key");
      expect(presented.recovery).toBe("open-settings");
      expect(presented.rawCode).toBe(code);
      expect(presented.rawMessage).toBe("401 invalid api key");
      expect(presented.title.length).toBeGreaterThan(0);
      expect(presented.guidance.length).toBeGreaterThan(0);
    }
  });

  it("maps transient and backend error codes to retry recovery", () => {
    for (const code of [
      "rate-limited",
      "timeout",
      "network",
      "transport",
      "protocol",
      "provider",
      "storage",
    ] as const) {
      const presented = presentError(code, `err for ${code}`);
      expect(presented.recovery).toBe("retry");
      expect(presented.rawCode).toBe(code);
      expect(presented.rawMessage).toBe(`err for ${code}`);
      expect(presented.title.length).toBeGreaterThan(0);
    }
  });

  it("maps cancelled to none recovery", () => {
    const presented = presentError("cancelled", "aborted by user");
    expect(presented.recovery).toBe("none");
    expect(presented.rawCode).toBe("cancelled");
    expect(presented.rawMessage).toBe("aborted by user");
  });

  it("falls back to generic retry copy for unknown, null, undefined, and empty codes", () => {
    const unknown = presentError("something-new", "boom");
    expect(unknown.recovery).toBe("retry");
    expect(unknown.rawCode).toBe("something-new");
    expect(unknown.rawMessage).toBe("boom");

    const fromNull = presentError(null, "no code");
    expect(fromNull.recovery).toBe("retry");
    expect(fromNull.rawCode).toBeNull();
    expect(fromNull.title).toBe(unknown.title);

    const fromUndefined = presentError(undefined, "missing");
    expect(fromUndefined.rawCode).toBeNull();
    expect(fromUndefined.recovery).toBe("retry");

    const fromEmpty = presentError("   ", "blank");
    expect(fromEmpty.rawCode).toBeNull();
    expect(fromEmpty.recovery).toBe("retry");
  });

  it("does not treat prototype property names or uppercase strings as known codes", () => {
    const proto = presentError("toString", "weird");
    expect(proto.recovery).toBe("retry");
    expect(proto.rawCode).toBe("toString");

    const upper = presentError("UNAUTHORIZED", "401");
    expect(upper.recovery).toBe("retry");
    expect(upper.rawCode).toBe("UNAUTHORIZED");
  });
});
