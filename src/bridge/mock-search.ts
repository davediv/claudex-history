// Search over the mock's corpus, by the core's rules (src-tauri/src/db/
// search.rs): every word must match, a quoted phrase matches whole, the
// last word matches as a prefix while it is typed, and a default search
// finds only what the person and the agent said. It does not find pieces
// inside words, as the core's trigram index does (D-100).

import type { ChipFilters } from "./generated/ChipFilters";
import type { FindPart } from "./generated/FindPart";
import type { Message } from "./generated/Message";
import type { SearchGroup } from "./generated/SearchGroup";
import type { SearchHit } from "./generated/SearchHit";
import type { SearchKind } from "./generated/SearchKind";
import type { SearchQuery } from "./generated/SearchQuery";
import type { SearchResults } from "./generated/SearchResults";
import type { Session } from "./generated/Session";
import type { SessionRow } from "./generated/SessionRow";
import type { SnippetPiece } from "./generated/SnippetPiece";
import { sameTag } from "../tags/names";
import { sessionKey } from "./keys";
import { searchable } from "./messages";

/** One thing every match needs: words in a row, the last maybe a prefix. */
type Term = { words: string[]; prefix: boolean };

const MAX_GROUPS = 50;
const MAX_HITS = 5;
/** How much text a snippet keeps on each side of its first match. */
const CONTEXT = 40;

/** The words in `text`, as the index splits it. */
function wordsOf(text: string): string[] {
  return text.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];
}

/** The query `text` as terms, as the core reads it; none when empty. */
export function parseQuery(text: string): Term[] {
  const terms: Term[] = [];
  let rest = text;
  for (;;) {
    rest = rest.trimStart();
    if (!rest) break;
    if (rest.startsWith('"')) {
      const end = rest.indexOf('"', 1);
      const inner = end < 0 ? rest.slice(1) : rest.slice(1, end);
      const words = wordsOf(inner);
      if (words.length) terms.push({ words, prefix: end < 0 });
      rest = end < 0 ? "" : rest.slice(end + 1);
      continue;
    }
    const match = /^[^\s"]+/.exec(rest);
    const word = match ? match[0] : rest;
    rest = rest.slice(word.length);
    const words = wordsOf(word);
    if (words.length) terms.push({ words, prefix: rest.length === 0 });
  }
  return terms;
}

/**
 * The terms a search looks for in `text`, as the core reads it: a last word
 * of one letter or digit still being typed is left out, and when nothing is
 * left the search asks for another (PRD §3.4).
 */
export function searchedTerms(text: string): {
  terms: Term[];
  tooShort: boolean;
} {
  const terms = parseQuery(text);
  const last = terms.at(-1);
  const typed = last?.prefix ? last.words.at(-1) : undefined;
  if (!last || typed === undefined || [...typed].length !== 1) {
    return { terms, tooShort: false };
  }
  const words = last.words.slice(0, -1);
  const kept = words.length
    ? [...terms.slice(0, -1), { words, prefix: false }]
    : terms.slice(0, -1);
  return { terms: kept, tooShort: kept.length === 0 };
}

function escape(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

/** A pattern finding `term` in text, ignoring case. */
function patternOf(term: Term): RegExp {
  const words = term.words.map(escape);
  const last = words.length - 1;
  const body = words
    .map((word, at) =>
      at === last && term.prefix ? `${word}[\\p{L}\\p{N}]*` : word,
    )
    .join("[^\\p{L}\\p{N}]+");
  return new RegExp(`(?<![\\p{L}\\p{N}])${body}(?![\\p{L}\\p{N}])`, "giu");
}

/** `text` around its first match, the matches marked. */
function snippetOf(text: string, patterns: RegExp[]): SnippetPiece[] {
  const ranges: [number, number][] = [];
  for (const pattern of patterns) {
    for (const match of text.matchAll(pattern)) {
      ranges.push([match.index, match.index + match[0].length]);
    }
  }
  ranges.sort((a, b) => a[0] - b[0]);
  const start = Math.max(0, (ranges[0]?.[0] ?? 0) - CONTEXT);
  const end = Math.min(text.length, (ranges[0]?.[1] ?? 0) + CONTEXT);
  const pieces: SnippetPiece[] = [];
  if (start > 0) pieces.push({ text: "…", matched: false });
  let at = start;
  for (const [from, to] of ranges) {
    if (from < at || from >= end) continue;
    if (from > at) pieces.push({ text: text.slice(at, from), matched: false });
    pieces.push({ text: text.slice(from, to), matched: true });
    at = to;
  }
  if (at < end) pieces.push({ text: text.slice(at, end), matched: false });
  if (end < text.length) pieces.push({ text: "…", matched: false });
  return pieces;
}

/** Whose words the `part` of `message` holds, as the core files them. */
function kindOf(message: Message, part: FindPart): SearchKind | null {
  switch (part) {
    case "text":
      if (message.kind.type === "marker" || message.author === "context") {
        return "context";
      }
      return message.author === "person" ? "person" : "agent";
    case "thinking":
      return "thinking";
    case "command":
    case "input":
    case "diff":
      return "toolInput";
    case "output":
      return "toolOutput";
    case "summary":
      return "context";
    default:
      return null;
  }
}

/** No chip at all. */
export const NO_CHIPS: ChipFilters = {
  sources: [],
  projects: [],
  branches: [],
  models: [],
  before: null,
  after: null,
  starred: false,
  tags: [],
};

/**
 * Whether `row`, whose session used `models`, holds every chip, as the
 * core decides it.
 */
export function holdsChips(
  row: SessionRow,
  chips: ChipFilters,
  models: readonly string[],
): boolean {
  const time = row.lastActive ? Date.parse(row.lastActive) : NaN;
  return (
    chips.sources.every((source) => source === row.source) &&
    chips.projects.every(
      (project) => project.toLowerCase() === (row.project ?? "").toLowerCase(),
    ) &&
    chips.branches.every((branch) => branch === (row.branch ?? "")) &&
    chips.models.every((model) =>
      models.some((used) => used.toLowerCase().startsWith(model.toLowerCase())),
    ) &&
    (chips.before === null || time < Date.parse(chips.before)) &&
    (chips.after === null || time >= Date.parse(chips.after)) &&
    (!chips.starred || row.starred) &&
    chips.tags.every((tag) => row.tags.some((held) => sameTag(held, tag)))
  );
}

/** What the mock's search sees: the sessions, their rows and messages. */
/**
 * The id of the session `id` from `source` is listed under: its own, or the
 * one that started it, however deeply nested (D-80). Undefined when a
 * subagent's parent is not known.
 */
function listedIdOf(
  sessions: Map<string, Session>,
  source: string,
  id: string,
): string | undefined {
  const walked = new Set<string>();
  for (let at: string | undefined = id; at;) {
    const session = sessions.get(sessionKey({ source, id: at }));
    if (session?.kind !== "subagent") return at;
    if (walked.has(at)) return undefined;
    walked.add(at);
    at = session.subagent?.parentId;
  }
  return undefined;
}

type SearchCorpus = {
  sessions: Session[];
  library: SessionRow[];
  transcripts: Record<string, Message[]>;
  /** Whether the library's filter lists a row. */
  lists: (row: SessionRow) => boolean;
};

/**
 * The messages `query` matches in `corpus`: what was said, and the work too
 * when it includes tools.
 */
export function mockSearch(
  query: SearchQuery,
  corpus: SearchCorpus,
): SearchResults {
  // What the person and the agent said; with tools, the work too (US-16).
  const kinds: readonly SearchKind[] = query.includeTools
    ? ["person", "agent", "thinking", "toolInput", "toolOutput"]
    : ["person", "agent"];
  const { terms, tooShort } = searchedTerms(query.text);
  if (terms.length === 0) return { groups: [], more: false, tooShort };
  const patterns = terms.map(patternOf);
  const rows = new Map(corpus.library.map((row) => [sessionKey(row), row]));
  const groups = new Map<string, SearchGroup>();

  const sessions = new Map(
    corpus.sessions.map((session) => [sessionKey(session), session]),
  );
  // Every transcript is searched: a session the corpus does not describe,
  // such as a generated one, is listed as itself.
  for (const [key, messages] of Object.entries(corpus.transcripts)) {
    const split = key.indexOf(":");
    const source = key.slice(0, split);
    const id = key.slice(split + 1);
    const listedId = listedIdOf(sessions, source, id);
    if (!listedId) continue;
    const row = rows.get(sessionKey({ source, id: listedId }));
    if (!row || !corpus.lists(row)) continue;
    const groupKey = sessionKey(row);
    for (const message of messages) {
      for (const { part, texts } of searchable(message)) {
        const kind = kindOf(message, part);
        if (!kind || !kinds.includes(kind)) continue;
        const text = texts.join("\n");
        if (!patterns.every((pattern) => text.match(pattern))) continue;
        const hit: SearchHit = {
          sessionId: id,
          inSubagent: id !== listedId,
          order: message.order,
          part,
          kind,
          snippet: snippetOf(text, patterns),
        };
        const group = groups.get(groupKey) ?? {
          session: row,
          hits: [],
          hitCount: 0,
        };
        group.hitCount += 1;
        if (group.hits.length < MAX_HITS) group.hits.push(hit);
        groups.set(groupKey, group);
      }
    }
  }

  const found = [...groups.values()].sort((a, b) =>
    query.order === "newest"
      ? (b.session.lastActive ?? "").localeCompare(a.session.lastActive ?? "")
      : b.hitCount - a.hitCount ||
        (b.session.lastActive ?? "").localeCompare(a.session.lastActive ?? ""),
  );
  return {
    groups: found.slice(0, MAX_GROUPS),
    more: found.length > MAX_GROUPS,
    tooShort: false,
  };
}
