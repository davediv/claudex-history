// How tokens and their estimated cost read (D-41).
import { describe, expect, it } from "vitest";

import { formatSpend, formatTokens } from "./spend";

describe("spend", () => {
  it("shows tokens when no price is known, and the estimate when one is", () => {
    const tokens = {
      input: 1_770,
      cacheRead: 1_700,
      cacheWrite: 0,
      output: 60,
      reasoning: 10,
    };
    expect(formatSpend({ tokens, cost: null, unpriced: true })).toBe(
      formatTokens(3_530),
    );
    expect(formatTokens(3_530)).toBe("3,530 tokens");
    expect(formatSpend({ tokens, cost: 1.5, unpriced: false })).toBe(
      "$1.50 est.",
    );
  });
});
