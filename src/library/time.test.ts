import { describe, expect, it } from "vitest";

import { formatAgo } from "./time";

const now = Date.parse("2026-11-30T12:00:00Z");

function ago(ms: number): string {
  return formatAgo(new Date(now - ms).toISOString(), now);
}

describe("the library's relative time", () => {
  it("counts minutes, hours, days and weeks, then shows the date", () => {
    expect(ago(20_000)).toBe("now");
    expect(ago(5 * 60_000)).toBe("5m");
    expect(ago(3 * 3_600_000)).toBe("3h");
    expect(ago(2 * 86_400_000)).toBe("2d");
    expect(ago(15 * 86_400_000)).toBe("2w");
    expect(formatAgo("2026-10-02T12:00:20Z", now)).toBe("Oct 2");
    expect(formatAgo("2025-09-14T12:00:00Z", now)).toBe("Sep 14, 2025");
  });
});
