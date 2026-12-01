import { describe, expect, it } from "vitest";

import {
  chipText,
  completeOperator,
  dateBounds,
  extractChips,
  makeChip,
  pendingOperator,
  searchText,
  toFilters,
} from "./operators";

describe("typed operators", () => {
  it("become chips once finished, the rest staying search text", () => {
    expect(extractChips("source:codex redirect")).toEqual({
      text: "redirect",
      chips: [{ kind: "source", value: "codex" }],
      error: null,
    });
    // The last token is still being typed until a space or Enter.
    expect(extractChips("redirect source:codex").chips).toEqual([]);
    expect(extractChips("redirect source:codex", true)).toEqual({
      text: "redirect ",
      chips: [{ kind: "source", value: "codex" }],
      error: null,
    });
  });

  it("read every operator, case aside", () => {
    const { chips } = extractChips(
      "SOURCE:claude project:quartz-app branch:feature/search model:gpt-5 before:2026-10 after:2026-09-15 ",
    );
    expect(chips).toEqual([
      { kind: "source", value: "claudeCode" },
      { kind: "project", value: "quartz-app" },
      { kind: "branch", value: "feature/search" },
      { kind: "model", value: "gpt-5" },
      { kind: "before", value: "2026-10" },
      { kind: "after", value: "2026-09-15" },
    ]);
  });

  it("take a value with spaces in quotes, and wait for the closing quote", () => {
    expect(extractChips('project:"my app" hello').chips).toEqual([
      { kind: "project", value: "my app" },
    ]);
    expect(extractChips('project:"my app').chips).toEqual([]);
    expect(extractChips('project:"my ').chips).toEqual([]);
    expect(chipText({ kind: "project", value: "my app" })).toBe(
      'project:"my app"',
    );
    expect(chipText({ kind: "source", value: "codex" })).toBe("source:codex");
  });

  it("leave an unknown operator as search text", () => {
    expect(extractChips("http://example.com lang:rust color:red ")).toEqual({
      text: "http://example.com lang:rust color:red ",
      chips: [],
      error: null,
    });
  });

  it("make is:starred and tag: chips, and refuse another is:", () => {
    expect(extractChips("ranking is:Starred tag:keep ")).toEqual({
      text: "ranking ",
      chips: [
        { kind: "is", value: "starred" },
        { kind: "tag", value: "keep" },
      ],
      error: null,
    });
    expect(extractChips('tag:"needs  review" ').chips).toEqual([
      { kind: "tag", value: "needs review" },
    ]);
    const refused = extractChips("is:pinned ");
    expect(refused.chips).toEqual([]);
    expect(refused.error).toMatch(/Use is:starred/);
    expect(
      toFilters([
        { kind: "is", value: "starred" },
        { kind: "tag", value: "keep" },
        { kind: "tag", value: "ranking" },
      ]),
    ).toMatchObject({ starred: true, tags: ["keep", "ranking"] });
  });

  it("refuse a date that is not one, with no chip", () => {
    for (const bad of ["2026-13", "2026-02-30", "26-10", "soon"]) {
      const extracted = extractChips(`before:${bad} `);
      expect(extracted.chips, bad).toEqual([]);
      expect(extracted.error, bad).toMatch(/is not a date/);
      expect(extracted.text, bad).toBe(`before:${bad} `);
    }
    expect(extractChips("after:2024-02-29 ").chips).toHaveLength(1);
  });

  it("refuse a source that is not one, and an empty value", () => {
    expect(makeChip("source", "gemini")).toEqual({
      error: "“gemini” is not a source. Use claude or codex.",
    });
    expect(makeChip("project", "  ")).toEqual({
      error: "A filter needs a value.",
    });
    expect(extractChips("project: x").chips).toEqual([]);
  });

  it("say which operator is being typed, and complete it", () => {
    expect(pendingOperator("redirect proj")).toBeNull();
    expect(pendingOperator("redirect project:qua")).toEqual({
      kind: "project",
      value: "qua",
    });
    expect(pendingOperator("project:qua ")).toBeNull();
    expect(
      completeOperator("redirect project:qua", "project", "quartz-app"),
    ).toBe("redirect project:quartz-app ");
  });

  it("leave an operator still being typed out of the search text", () => {
    expect(searchText("redirect source:cod")).toBe("redirect ");
    expect(searchText("source:")).toBe("");
    expect(searchText("redirect loop")).toBe("redirect loop");
    expect(searchText("lang:rust")).toBe("lang:rust");
  });

  it("combine into filters that must all hold", () => {
    expect(
      toFilters([
        { kind: "source", value: "codex" },
        { kind: "before", value: "2026-10" },
        { kind: "before", value: "2026-11-15" },
        { kind: "after", value: "2026" },
        { kind: "after", value: "2025-06" },
      ]),
    ).toEqual({
      sources: ["codex"],
      projects: [],
      branches: [],
      models: [],
      before: "2026-10-01T00:00:00.000Z",
      after: "2027-01-01T00:00:00.000Z",
      starred: false,
      tags: [],
    });
    expect(dateBounds("2026-10-15")).toEqual({
      start: new Date("2026-10-15T00:00:00Z"),
      end: new Date("2026-10-16T00:00:00Z"),
    });
  });
});
