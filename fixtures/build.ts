#!/usr/bin/env bun
/**
 * Generator for the synthetic fixture corpus (TEST-P1-001).
 *
 * Writes fixtures/claude (a relocated Claude Code store), fixtures/codex (a
 * relocated Codex store), fixtures/expected.json, and the generated sections of
 * fixtures/README.md. Every id, path, name, time and sentence below is invented;
 * nothing is copied from a real transcript (D-98).
 *
 *   bun fixtures/build.ts
 *
 * Needs only Bun: the .zst rollouts are written with Bun.zstdCompressSync and
 * state_5.sqlite with bun:sqlite. The output is byte-for-byte the same on every
 * run for a given Bun version (on macOS, bun:sqlite uses the system SQLite).
 *
 * Each record is written together with what a reader is expected to make of
 * it (a message with an author and a kind, or nothing), so the figures in the
 * guide come from the same code that wrote the files.
 */
import { Database, constants as sqlite } from "bun:sqlite";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { userInfo } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const CLAUDE_STORE = join(HERE, "claude");
const CODEX_STORE = join(HERE, "codex");

// ---------------------------------------------------------------------------
// Fixture folders (created by fixtures/setup-repos.sh)
// ---------------------------------------------------------------------------

const ROOT = "/tmp/claudex-fixtures";
const DIR = {
  quartz: `${ROOT}/quartz-app`,
  quartzApi: `${ROOT}/quartz-app/packages/api`,
  quartzWorktree: `${ROOT}/quartz-app-feature`,
  harbor: `${ROOT}/harbor-cli`,
  scratch: `${ROOT}/scratch-notes`,
  gone: `${ROOT}/gone-project`,
  oldClone: `${ROOT}/quartz-app-old-clone`,
};
const REMOTE = {
  quartz: "https://example.com/fixtures/quartz-app.git",
  harbor: "https://example.com/fixtures/harbor-cli.git",
};
/** Project each folder resolves to (D-32, D-95, D-107). */
const PROJECT_OF: Record<string, string> = {
  [DIR.quartz]: "quartz-app",
  [DIR.quartzApi]: "quartz-app",
  [DIR.quartzWorktree]: "quartz-app",
  [DIR.harbor]: "harbor-cli",
  [DIR.scratch]: "scratch-notes",
  [DIR.gone]: DIR.gone,
  [DIR.oldClone]: "quartz-app", // folder gone; joined by its recorded remote
};
/** Home folder of the made-up machine that "wrote" the stores. */
const FAKE_HOME = "/Users/fixture-user";

const MODEL = {
  opus: "claude-opus-4-5-20251101",
  sonnet: "claude-sonnet-4-5-20250929",
  haiku: "claude-haiku-4-5-20251001",
  codex53: "gpt-5.3-codex",
  codex51: "gpt-5.1-codex",
  codexMini: "gpt-5.1-codex-mini",
  unpriced: "fixture-unpriced-model",
};

/** Claude Code's CLI version, unless a session says otherwise. */
const CLAUDE_CLI = "2.1.332";
/** Codex's CLI version, unless a rollout says otherwise. */
const CODEX_CLI = "0.172.0";

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

const pad = (n: number, width: number) => String(n).padStart(width, "0");
const hex = (n: number, width: number) => n.toString(16).padStart(width, "0");

function writeFile(path: string, data: string | Uint8Array) {
  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, data);
}

class Clock {
  private ms: number;
  constructor(iso: string) {
    this.ms = Date.parse(iso);
  }
  /** Moves on a few seconds (plus a fixed odd number of milliseconds). */
  tick(seconds = 4): string {
    this.ms += seconds * 1000 + 137;
    return this.now();
  }
  jump(iso: string) {
    this.ms = Date.parse(iso);
  }
  now(): string {
    return new Date(this.ms).toISOString();
  }
  epochSeconds(): number {
    return Math.floor(this.ms / 1000);
  }
  epochMs(): number {
    return this.ms;
  }
}

type Author = "person" | "agent" | "context";
type MsgKind = "text" | "thinking" | "toolCall" | "marker" | "unrecognised";
interface Msg {
  author: Author;
  kind: MsgKind;
  abandoned?: boolean;
}
type Kind = "mine" | "headless" | "subagent";

/** How the guide names each kind. */
const KIND_LABEL: Record<Kind, string> = {
  mine: "Mine",
  headless: "Headless",
  subagent: "Subagent",
};

/** Token counts normalised across both sources. `reasoning` is part of `output`. */
interface Tokens {
  input: number;
  cacheRead: number;
  cacheWrite: number;
  output: number;
  reasoning: number;
}
const zero = (): Tokens => ({
  input: 0,
  cacheRead: 0,
  cacheWrite: 0,
  output: 0,
  reasoning: 0,
});
function add(a: Tokens, b: Tokens): Tokens {
  return {
    input: a.input + b.input,
    cacheRead: a.cacheRead + b.cacheRead,
    cacheWrite: a.cacheWrite + b.cacheWrite,
    output: a.output + b.output,
    reasoning: a.reasoning + b.reasoning,
  };
}
const totalOf = (t: Tokens) => t.input + t.cacheRead + t.cacheWrite + t.output;
const tk = (
  input: number,
  cacheRead: number,
  cacheWrite: number,
  output: number,
  reasoning = 0,
): Tokens => ({
  input,
  cacheRead,
  cacheWrite,
  output,
  reasoning,
});

/** Everything the guide and expected.json say about one session. */
interface Summary {
  key: string;
  source: "claudeCode" | "codex";
  kind: Kind;
  id: string;
  files: string[];
  title: string | null;
  titleFrom: string;
  startFolder: string;
  folders: string[];
  project: string;
  branch: string | null;
  versions: string[];
  parent: string | null;
  spawnedBy: string | null;
  label: string | null;
  messages: Msg[];
  malformed: number;
  unfinishedLastLine: boolean;
  pairedToolResults: number;
  tokens: Tokens;
  byModel: Record<string, Tokens>;
  turns: { turnId: string; model: string; tokens: Tokens }[] | null;
  raw: Record<string, number>;
  exercises: string;
}

/**
 * Bookkeeping both sources share: the lines of one session file, the messages
 * a reader is expected to make of them, and the planted faults.
 */
abstract class SessionWriter {
  readonly lines: string[] = [];
  readonly msgs: Msg[] = [];
  readonly clock: Clock;
  firstPrompt: string | null = null;
  malformed = 0;
  /** A last line cut off mid-record, written without a newline. */
  unfinished: string | null = null;
  pairedToolResults = 0;

  constructor(start: string) {
    this.clock = new Clock(start);
  }

  /** A line that does not parse; a reader counts it and moves on. */
  malformedLine(text: string) {
    this.lines.push(text);
    this.malformed++;
  }

  render(): string {
    const body = this.lines.join("\n") + "\n";
    return this.unfinished === null ? body : body + this.unfinished;
  }
}

// ---------------------------------------------------------------------------
// Claude Code
// ---------------------------------------------------------------------------

const THINKING_SIGNATURE = Buffer.from(
  "FIXTURE-THINKING-SIGNATURE-NOT-REAL",
).toString("base64");
/** A 1x1 PNG, used for the pasted image. */
const PNG_1X1 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

interface CCOptions {
  key: string;
  no: number;
  sessionId: string;
  cwd: string;
  branch: string;
  version: string;
  entrypoint: string;
  start: string;
  kind: Kind;
  exercises: string;
  /** Set for a subagent transcript. */
  agentId?: string;
}

interface ToolRef {
  id: string;
  uuid: string;
  name: string;
}

class ClaudeSession extends SessionWriter {
  readonly replies = new Map<string, { model: string; tokens: Tokens }>();
  readonly folders: string[] = [];
  readonly versions: string[] = [];
  readonly customTitles: string[] = [];
  readonly aiTitles: string[] = [];
  readonly extraFiles: { rel: string; content: string }[] = [];
  firstBranch: string | null = null;
  last: string | null = null;
  cwd: string;
  branch: string;
  version: string;
  private uuidCount = 0;
  private idCount = 0;
  private abandoned = false;

  constructor(readonly o: CCOptions) {
    super(o.start);
    this.cwd = o.cwd;
    this.branch = o.branch;
    this.version = o.version;
  }

  get folderName() {
    return encodeClaudeFolder(this.o.cwd);
  }

  uuid() {
    return `c1a0de${pad(this.o.no, 2)}-0000-4000-9000-${hex(++this.uuidCount, 12)}`;
  }

  id(prefix: string) {
    return `${prefix}01FX${pad(this.o.no, 2)}${pad(++this.idCount, 18)}`;
  }

  /** Marks the records written inside `fn` as an abandoned (rewound) attempt. */
  abandon(fn: () => void) {
    this.abandoned = true;
    fn();
    this.abandoned = false;
  }

  private common(type: string): Record<string, unknown> {
    const r: Record<string, unknown> = {
      parentUuid: this.last,
      isSidechain: Boolean(this.o.agentId),
      userType: "external",
      cwd: this.cwd,
      sessionId: this.o.sessionId,
      version: this.version,
      gitBranch: this.branch,
      entrypoint: this.o.entrypoint,
    };
    if (this.o.agentId) r.agentId = this.o.agentId;
    r.type = type;
    return r;
  }

  private emit(r: Record<string, unknown>, msg?: Msg): string {
    const uuid = (r.uuid as string | undefined) ?? this.uuid();
    r.uuid = uuid;
    r.timestamp = this.clock.tick();
    this.lines.push(JSON.stringify(r));
    this.last = uuid;
    if (!this.folders.includes(this.cwd)) this.folders.push(this.cwd);
    if (!this.versions.includes(this.version)) this.versions.push(this.version);
    if (this.firstBranch === null) this.firstBranch = this.branch;
    if (msg) this.msgs.push(this.abandoned ? { ...msg, abandoned: true } : msg);
    return uuid;
  }

  /** A record outside the uuid chain (titles and most plumbing). */
  unlinked(r: Record<string, unknown>) {
    this.lines.push(JSON.stringify(r));
  }

  /** What the person typed. In a subagent transcript this is the parent agent's task. */
  prompt(content: string | unknown[], extra: Record<string, unknown> = {}) {
    const r = this.common("user");
    r.message = { role: "user", content };
    Object.assign(r, extra);
    const author: Author = this.o.agentId ? "agent" : "person";
    if (author === "person" && this.firstPrompt === null) {
      this.firstPrompt =
        typeof content === "string"
          ? content
          : ((content as { type: string; text?: string }[]).find(
              (b) => b.type === "text",
            )?.text ?? "");
    }
    return this.emit(r, { author, kind: "text" });
  }

  /** A user-role record the person did not type (D-77). */
  context(content: string, extra: Record<string, unknown> = {}) {
    const r = this.common("user");
    Object.assign(r, extra);
    r.message = { role: "user", content };
    return this.emit(r, { author: "context", kind: "text" });
  }

  /** One API reply; its blocks are written one record each, sharing message.id and usage (D-106). */
  reply(
    model: string,
    tokens: Tokens,
    stop: "tool_use" | "end_turn",
    details = true,
  ) {
    const msgId = this.id("msg_");
    const requestId = this.id("req_");
    this.replies.set(msgId, { model, tokens });
    const usage: Record<string, unknown> = {
      input_tokens: tokens.input,
      cache_creation_input_tokens: tokens.cacheWrite,
      cache_read_input_tokens: tokens.cacheRead,
      cache_creation: {
        ephemeral_5m_input_tokens: 0,
        ephemeral_1h_input_tokens: tokens.cacheWrite,
      },
      output_tokens: tokens.output,
    };
    if (details)
      usage.output_tokens_details = { thinking_tokens: tokens.reasoning };
    usage.server_tool_use = { web_search_requests: 0, web_fetch_requests: 0 };
    usage.service_tier = "standard";
    let blockIndex = 0;
    const block = (content: Record<string, unknown>, msg: Msg) => {
      const r = this.common("assistant");
      r.message = {
        id: msgId,
        type: "message",
        role: "assistant",
        model,
        content: [content],
        stop_reason: stop,
        stop_sequence: null,
        usage,
      };
      r.requestId = requestId;
      r.apiBlockIndex = blockIndex++;
      return this.emit(r, msg);
    };
    return {
      text: (text: string) =>
        block({ type: "text", text }, { author: "agent", kind: "text" }),
      thinking: (thinking: string) =>
        block(
          { type: "thinking", thinking, signature: THINKING_SIGNATURE },
          { author: "agent", kind: "thinking" },
        ),
      tool: (name: string, input: Record<string, unknown>): ToolRef => {
        const id = this.id("toolu_");
        const uuid = block(
          { type: "tool_use", id, name, input, caller: { type: "direct" } },
          { author: "agent", kind: "toolCall" },
        );
        return { id, uuid, name };
      },
    };
  }

  /** The result of a tool call; it belongs to the call and adds no message. */
  toolResult(
    tool: ToolRef,
    content: string | unknown[],
    toolUseResult: unknown,
    isError = false,
    extra: Record<string, unknown> = {},
  ) {
    const r = this.common("user");
    r.message = {
      role: "user",
      content: [
        {
          tool_use_id: tool.id,
          type: "tool_result",
          content,
          is_error: isError,
        },
      ],
    };
    Object.assign(r, extra);
    r.toolUseResult = toolUseResult;
    r.sourceToolAssistantUUID = tool.uuid;
    this.pairedToolResults++;
    return this.emit(r);
  }

  system(subtype: string, fields: Record<string, unknown>, msg?: Msg) {
    const r = this.common("system");
    r.subtype = subtype;
    Object.assign(r, fields);
    return this.emit(r, msg);
  }

  /** Plumbing that sits in the uuid chain; skipped by design (D-08). */
  attachment(attachment: Record<string, unknown>) {
    const r = this.common("attachment");
    r.attachment = attachment;
    return this.emit(r);
  }

  /** The summary after a compaction boundary: it belongs to the marker and adds no message. */
  compactSummary(content: string) {
    const r = this.common("user");
    r.message = { role: "user", content };
    r.isCompactSummary = true;
    r.isVisibleInTranscriptOnly = true;
    return this.emit(r);
  }

  title(kind: "custom" | "ai", text: string) {
    if (kind === "custom") {
      this.customTitles.push(text);
      this.unlinked({
        type: "custom-title",
        customTitle: text,
        sessionId: this.o.sessionId,
      });
    } else {
      this.aiTitles.push(text);
      this.unlinked({
        type: "ai-title",
        aiTitle: text,
        sessionId: this.o.sessionId,
      });
    }
  }

  /** A record type no reader knows: kept as an unrecognised message (D-78). */
  unknown(r: Record<string, unknown>) {
    this.lines.push(JSON.stringify(r));
    this.msgs.push({ author: "context", kind: "unrecognised" });
  }
}

/** Claude Code's folder name for a working folder: every non-alphanumeric character becomes "-" (D-45). */
function encodeClaudeFolder(cwd: string) {
  return cwd.replace(/[^A-Za-z0-9]/g, "-");
}

const ccId = (no: number) => `c1a0de00-0000-4000-8000-${pad(no, 12)}`;
const agentIdFor = (no: number) => `ac0ffee${pad(no, 10)}`;

function bashResult(stdout: string) {
  return {
    stdout,
    stderr: "",
    interrupted: false,
    isImage: false,
    noOutputExpected: false,
  };
}

function readResult(filePath: string, content: string) {
  const numbered = content
    .split("\n")
    .filter((line, i, all) => line !== "" || i < all.length - 1)
    .map((line, i) => `${String(i + 1).padStart(6, " ")}\t${line}`)
    .join("\n");
  const numLines = numbered.split("\n").length;
  return {
    content: numbered,
    toolUseResult: {
      type: "text",
      file: { filePath, content, numLines, startLine: 1, totalLines: numLines },
    },
  };
}

function writeResult(filePath: string, content: string) {
  return {
    content: `File created successfully at: ${filePath}`,
    toolUseResult: {
      type: "create",
      filePath,
      content,
      structuredPatch: [],
      originalFile: null,
      userModified: false,
    },
  };
}

/** A subagent transcript with its metadata file, and the session that started it. */
interface ClaudeSubagent {
  parent: ClaudeSession;
  sub: ClaudeSession;
  meta: Record<string, unknown>;
}

// --- Planted secrets (D-87). All fake; they exist to test masking. ---------

function fill(prefix: string, length: number, alphabet = "FAKE0fixture") {
  let out = prefix;
  for (let i = 0; out.length < length; i++)
    out += alphabet[i % alphabet.length];
  return out.slice(0, length);
}
const b64url = (s: string) => Buffer.from(s).toString("base64url");

const SECRET = {
  anthropic: fill("sk-ant-api03-FAKEfixtureKey", 13 + 93) + "AA",
  // Real keys carry a fixed marker mid-string that secret scanners such as
  // GitHub push protection take for a live key, so this one leaves it out.
  openai: fill("sk-proj-FAKEfixture", 8 + 156),
  awsKeyId: "AKIAFAKEFIXTURE00001",
  awsSecret: fill("FAKE/fixture+AwsSecret", 40, "0123456789ABCDEF"),
  github: fill("ghp_FAKEfixture", 4 + 36, "0123456789ABCDEF"),
  jwt: [
    b64url(JSON.stringify({ alg: "HS256", typ: "JWT" })),
    b64url(
      JSON.stringify({
        sub: "fixture-user-0001",
        name: "Fake Fixture",
        iat: 1795000000,
      }),
    ),
    b64url("FAKE-FIXTURE-SIGNATURE-NOT-A-REAL-ONE"),
  ].join("."),
  privateKey: [
    "-----BEGIN PRIVATE KEY-----",
    fill("MIIEvQIBADANBgkqhkiG9w0BAQEFAASCFAKEFIXTURE", 64, "FAKEFIXTURE0123"),
    fill("FAKEFIXTUREPRIVATEKEYMATERIALNOTREAL", 64, "0123456789ABCDEF"),
    fill("FIXTUREONLY", 40, "AB") + "==",
    "-----END PRIVATE KEY-----",
  ].join("\n"),
  nameValue: "DB_PASSWORD=fixture-fake-password-7731",
};
const LOOKALIKE = {
  commit: "3f9c2a7e5b1d4c8a9e0f6b2d7c4a1e8f5b3d9c0a",
  uuid: "6f1e2d3c-4b5a-4968-8776-5a4b3c2d1e0f",
  env: ["NODE_ENV=production", "PORT=8080", "LOG_LEVEL=debug"],
};

// --- Marker phrases for search tests ----------------------------------------

const MARKER = {
  bothSources: "cobalt heron migration",
  toolOutputOnly: "obsidianwombat",
  persistedFileOnly: "bergamotlantern",
  thinkingOnly: "saffronglacier",
  commandOnly: "marzipanpylon",
  subagentOnly: "tamarindbeacon",
  abandonedOnly: "juniperanvil",
  largeLineOnly: "ultramarinefinch",
  headlessOnly: "cinnabarferry",
  archivedOnly: "walrusmeridian",
  codexSubagentOnly: "heliotropecanyon",
};

// --- The Claude Code sessions -------------------------------------------------

function buildClaude() {
  const { main, subagents } = ccMain();
  const sessions = [
    main,
    ccContext(),
    ccRewind(),
    ccMultifolder(),
    ccDesktop(),
    ccPrint(),
    ccRobust(),
    ccLarge(),
    ccSecrets(),
  ];
  return { sessions, subagents };
}

// cc-main --------------------------------------------------------------------
function ccMain() {
  const subagents: ClaudeSubagent[] = [];
  const main = new ClaudeSession({
    key: "cc-main",
    no: 1,
    sessionId: ccId(1),
    cwd: DIR.quartz,
    branch: "main",
    version: CLAUDE_CLI,
    entrypoint: "cli",
    start: "2026-11-24T12:00:00.000Z",
    kind: "mine",
    exercises:
      "Every content block (text, thinking, tool use, tool result, image); two custom titles and an AI title (the last custom title wins); a reply split across three records with one usage; parallel tool calls; an Edit with a structured patch; a stored tool-result file; two subagents (one finished in line, one in the background and reported by a task notification).",
  });
  main.unlinked({
    type: "permission-mode",
    permissionMode: "default",
    sessionId: main.o.sessionId,
  });
  main.attachment({ type: "date", date: "2026-11-24" });
  main.prompt([
    {
      type: "text",
      text: `Search results rank stale notes above fresh ones, see the screenshot. Plan the ${MARKER.bothSources} for the ranking module, then fix the ordering.`,
    },
    {
      type: "image",
      source: { type: "base64", media_type: "image/png", data: PNG_1X1 },
    },
  ]);
  {
    const r = main.reply(MODEL.opus, tk(6, 14200, 3100, 412, 160), "tool_use");
    r.thinking(
      `The ranking probably sorts by score alone. The old ${MARKER.thinkingOnly} heuristic weighted age, so read rank.ts before changing anything.`,
    );
    r.text("I'll start by reading the ranking code.");
    const read = r.tool("Read", {
      file_path: `${DIR.quartz}/src/search/rank.ts`,
    });
    const file =
      "export function rank(notes: Note[]): Note[] {\n  return [...notes].sort((a, b) => b.score - a.score);\n}\n";
    const res = readResult(`${DIR.quartz}/src/search/rank.ts`, file);
    main.toolResult(read, res.content, res.toolUseResult);
  }
  main.title("ai", "Improve search result ranking");
  {
    // Two tool calls in one reply, each followed by its result.
    const r = main.reply(MODEL.opus, tk(4, 17400, 820, 236, 40), "tool_use");
    const bash = r.tool("Bash", {
      command: `rg --count ${MARKER.commandOnly} src/ ; bun test src/search`,
      description: "Run the search tests",
    });
    const out = `src/search/rank.test.ts:\n(pass) rank > keeps equal scores stable\n(fail) rank > ${MARKER.toolOutputOnly} fixture sorts newest first\n\n 1 pass\n 1 fail\nRan 2 tests across 1 file.`;
    main.toolResult(bash, out, bashResult(out));
    const grep = r.tool("Grep", {
      pattern: "rank\\(",
      path: "src",
      output_mode: "files_with_matches",
    });
    main.toolResult(
      grep,
      "Found 2 files\nsrc/search/index.ts\nsrc/search/rank.test.ts",
      {
        mode: "files_with_matches",
        filenames: ["src/search/index.ts", "src/search/rank.test.ts"],
        numFiles: 2,
      },
    );
  }
  {
    const r = main.reply(MODEL.opus, tk(3, 18300, 640, 318, 0), "tool_use");
    const filePath = `${DIR.quartz}/src/search/rank.ts`;
    const oldString = "  return [...notes].sort((a, b) => b.score - a.score);";
    const newString =
      "  return [...notes].sort(\n    (a, b) => b.score - a.score || b.updatedAt - a.updatedAt,\n  );";
    const edit = r.tool("Edit", {
      file_path: filePath,
      old_string: oldString,
      new_string: newString,
      replace_all: false,
    });
    main.toolResult(
      edit,
      `The file ${filePath} has been updated successfully.`,
      {
        filePath,
        oldString,
        newString,
        originalFile:
          "export function rank(notes: Note[]): Note[] {\n  return [...notes].sort((a, b) => b.score - a.score);\n}\n",
        structuredPatch: [
          {
            oldStart: 1,
            oldLines: 3,
            newStart: 1,
            newLines: 5,
            lines: [
              " export function rank(notes: Note[]): Note[] {",
              "-  return [...notes].sort((a, b) => b.score - a.score);",
              "+  return [...notes].sort(",
              "+    (a, b) => b.score - a.score || b.updatedAt - a.updatedAt,",
              "+  );",
              " }",
            ],
          },
        ],
        userModified: false,
        replaceAll: false,
      },
    );
    main.attachment({
      type: "edited_text_file",
      filename: filePath,
      snippet: "2:  return [...notes].sort(",
    });
  }
  {
    // A tool output too large for the transcript, stored beside it (D-50).
    const r = main.reply(MODEL.opus, tk(3, 19100, 1450, 140, 0), "tool_use");
    const bash = r.tool("Bash", {
      command: "bun test --reporter=verbose",
      description: "Run the whole test suite",
    });
    const lines: string[] = [];
    for (let i = 1; i <= 520; i++) {
      lines.push(
        `(pass) suite ${pad(Math.ceil(i / 20), 2)} > case ${pad(i, 4)} returns the expected ranking order`,
      );
    }
    lines.push(
      `(pass) suite 27 > case 0521 ${MARKER.persistedFileOnly} keeps archived notes searchable`,
    );
    lines.push("", " 521 pass", " 0 fail", "Ran 521 tests across 27 files.");
    const full = lines.join("\n") + "\n";
    const bytes = Buffer.byteLength(full);
    const rel = `${main.o.sessionId}/tool-results/${bash.id}.txt`;
    const recordedPath = `${FAKE_HOME}/.claude/projects/${main.folderName}/${rel}`;
    const preview = full.slice(0, 2048);
    const content = `<persisted-output>\nOutput too large (${(bytes / 1024).toFixed(1)}KB). Full output saved to: ${recordedPath}\n\nPreview (first 2KB):\n${preview}\n...\n</persisted-output>`;
    main.toolResult(bash, content, {
      ...bashResult(full),
      persistedOutputPath: recordedPath,
      persistedOutputSize: bytes,
    });
    main.extraFiles.push({ rel, content: full });
  }
  // Subagent 1: runs in line; its result comes back as the tool result.
  const sub1Prompt =
    "List every caller of rank() under src/ and say whether any of them relies on the old ordering. Report file and line.";
  const sub1Report = `Two callers: src/search/index.ts:8 and src/search/rank.test.ts:4. Neither relies on the old tie order. Probe id ${MARKER.subagentOnly}.`;
  {
    const r = main.reply(MODEL.opus, tk(5, 20400, 380, 205, 64), "tool_use");
    r.thinking("Two independent checks remain; hand them to subagents.");
    const agent = r.tool("Agent", {
      description: "Survey ranking call sites",
      prompt: sub1Prompt,
      subagent_type: "general-purpose",
    });
    const agent1 = ccMainAgent1(main, agent, sub1Prompt, sub1Report);
    subagents.push(agent1);
    main.clock.jump(agent1.sub.clock.now());
    main.toolResult(agent, [{ type: "text", text: sub1Report }], {
      status: "completed",
      prompt: sub1Prompt,
      agentId: agentIdFor(1),
      content: [{ type: "text", text: sub1Report }],
      totalDurationMs: 21000,
      totalTokens: 9908,
      totalToolUseCount: 1,
    });
  }
  // Subagent 2: launched in the background; its result arrives as a task notification.
  const sub2Prompt =
    "Read docs/ranking.md and summarise what it promises about tie ordering, in two sentences.";
  const sub2Report =
    "The doc promises a stable order for equal scores. It says nothing about update time.";
  {
    const r = main.reply(MODEL.opus, tk(3, 21000, 260, 120, 0), "tool_use");
    const agent = r.tool("Agent", {
      description: "Check the ranking docs",
      prompt: sub2Prompt,
      subagent_type: "Explore",
      run_in_background: true,
    });
    const outputFile = `/tmp/claude-fixture/tasks/${agentIdFor(2)}.output`;
    main.toolResult(
      agent,
      [
        {
          type: "text",
          text: `Async agent launched successfully.\nagentId: ${agentIdFor(2)}\nThe agent is working in the background. You will be notified automatically when it completes.`,
        },
      ],
      {
        isAsync: true,
        status: "async_launched",
        agentId: agentIdFor(2),
        description: "Check the ranking docs",
        prompt: sub2Prompt,
        outputFile,
        canReadOutputFile: true,
      },
    );
    const agent2 = ccMainAgent2(main, agent, sub2Prompt, sub2Report);
    subagents.push(agent2);
    main.clock.jump(agent2.sub.clock.now());
    main.context(
      `<task-notification>\n<task-id>${agentIdFor(2)}</task-id>\n<tool-use-id>${agent.id}</tool-use-id>\n<output-file>${outputFile}</output-file>\n<status>completed</status>\n<summary>Agent "Check the ranking docs" completed</summary>\n<result>${sub2Report}</result>\n</task-notification>`,
      { origin: { kind: "task-notification" }, promptSource: "system" },
    );
  }
  main
    .reply(MODEL.opus, tk(4, 21600, 520, 286, 0), "end_turn")
    .text(
      `Fixed: equal scores now fall back to the newest update. Neither caller depended on the old order, and the docs only promise stability. The ${MARKER.bothSources} plan is in PLAN.md.`,
    );
  main.unlinked({
    type: "last-prompt",
    lastPrompt: "Search results rank stale notes above fresh ones",
    leafUuid: main.last,
    sessionId: main.o.sessionId,
  });
  main.title("custom", "Search ranking plan");
  main.prompt("Thanks. Keep the old ordering behind a flag for one release.");
  main
    .reply(MODEL.opus, tk(5, 22300, 410, 198, 0), "end_turn")
    .text(
      "Done: `rank(notes, { legacy: true })` keeps the old order, and the flag is noted in CHANGELOG.md.",
    );
  main.title("custom", "Fix search ranking");
  main.unlinked({
    type: "file-history-snapshot",
    messageId: main.last,
    snapshot: {
      messageId: main.last,
      trackedFileBackups: {},
      timestamp: main.clock.now(),
    },
    isSnapshotUpdate: false,
  });
  return { main, subagents };
}

// cc-main/agent-1: runs in line; its result comes back as the tool result.
function ccMainAgent1(
  main: ClaudeSession,
  agent: ToolRef,
  prompt: string,
  report: string,
): ClaudeSubagent {
  const sub = new ClaudeSession({
    key: "cc-main/agent-1",
    no: 10,
    sessionId: main.o.sessionId,
    agentId: agentIdFor(1),
    cwd: DIR.quartz,
    branch: "main",
    version: CLAUDE_CLI,
    entrypoint: "cli",
    start: main.clock.now(),
    kind: "subagent",
    exercises:
      "A subagent transcript and its metadata file, linked to the parent's Agent call by toolUseId (D-06).",
  });
  sub.prompt(prompt);
  {
    const s = sub.reply(MODEL.haiku, tk(8, 2900, 1800, 96, 30), "tool_use");
    s.thinking("Search for call sites of rank( under src.");
    const g = s.tool("Grep", {
      pattern: "rank\\(",
      path: "src",
      output_mode: "content",
      "-n": true,
    });
    sub.toolResult(
      g,
      "src/search/index.ts:8:  return rank(hits);\nsrc/search/rank.test.ts:4:  expect(rank(notes)).toEqual(sorted);",
      { mode: "content", numFiles: 2, filenames: [], content: "", numLines: 2 },
    );
  }
  sub.reply(MODEL.haiku, tk(6, 4700, 310, 88, 0), "end_turn").text(report);
  return {
    parent: main,
    sub,
    meta: {
      agentType: "general-purpose",
      isBuiltIn: true,
      launchedWithDefaults: true,
      description: "Survey ranking call sites",
      toolUseId: agent.id,
      spawnDepth: 1,
      requestShape: "background",
      requestNonInteractive: true,
      model: MODEL.haiku,
      finished: true,
    },
  };
}

// cc-main/agent-2: launched in the background; its result arrives as a task notification.
function ccMainAgent2(
  main: ClaudeSession,
  agent: ToolRef,
  prompt: string,
  report: string,
): ClaudeSubagent {
  const sub = new ClaudeSession({
    key: "cc-main/agent-2",
    no: 11,
    sessionId: main.o.sessionId,
    agentId: agentIdFor(2),
    cwd: DIR.quartz,
    branch: "main",
    version: CLAUDE_CLI,
    entrypoint: "cli",
    start: main.clock.now(),
    kind: "subagent",
    exercises:
      "A background subagent; the parent learns its result from a task-notification context record, and the metadata file links it to the spawning call.",
  });
  sub.prompt(prompt);
  {
    const s = sub.reply(MODEL.haiku, tk(9, 2900, 1650, 70, 0), "tool_use");
    const read = s.tool("Read", { file_path: `${DIR.quartz}/docs/ranking.md` });
    const doc = "# Ranking\n\nEqual scores keep their original order.\n";
    const res = readResult(`${DIR.quartz}/docs/ranking.md`, doc);
    sub.toolResult(read, res.content, res.toolUseResult);
  }
  sub.reply(MODEL.haiku, tk(5, 4550, 140, 52, 0), "end_turn").text(report);
  return {
    parent: main,
    sub,
    meta: {
      agentType: "Explore",
      isBuiltIn: true,
      launchedWithDefaults: true,
      description: "Check the ranking docs",
      toolUseId: agent.id,
      spawnDepth: 1,
      requestShape: "background",
      requestNonInteractive: true,
      model: MODEL.haiku,
      finished: true,
    },
  };
}

// cc-context -----------------------------------------------------------------
function ccContext() {
  const ctx = new ClaudeSession({
    key: "cc-context",
    no: 2,
    sessionId: ccId(2),
    cwd: DIR.quartzApi,
    branch: "main",
    version: CLAUDE_CLI,
    entrypoint: "cli",
    start: "2026-11-20T12:00:00.000Z",
    kind: "mine",
    exercises:
      "Context the person did not type: a system reminder, hook output (in a reminder and in a stop-hook summary), a slash-command wrapper with its caveat and output, and a compaction boundary with its summary. Started in a repository subfolder. AI title only.",
  });
  ctx.context(
    "<system-reminder>\nThe user opened the file packages/api/src/routes.ts in the IDE. This may or may not be related to the current task.\n</system-reminder>",
    { isMeta: true },
  );
  ctx.context(
    "<local-command-caveat>Caveat: The messages below were generated by the user while running local commands. DO NOT respond to these messages or otherwise consider them in your response unless the user explicitly asks you to.</local-command-caveat>",
    { isMeta: true },
  );
  ctx.context(
    "<command-name>/context</command-name>\n            <command-message>context</command-message>\n            <command-args></command-args>",
  );
  ctx.context(
    "<local-command-stdout>Context usage: 18k of 200k tokens (9%)</local-command-stdout>",
  );
  ctx.prompt("Walk me through how packages/api is laid out.");
  ctx.context(
    "<system-reminder>\nUserPromptSubmit hook success: api tests last passed at 11:58 (fixture hook output)\n</system-reminder>",
    { isMeta: true },
  );
  {
    const r = ctx.reply(MODEL.sonnet, tk(10, 9800, 4200, 342, 120), "end_turn");
    r.thinking("Describe the three folders under src and how they connect.");
    r.text(
      "packages/api has three parts: `routes.ts` declares the endpoints, `schema.ts` validates input, and `index.ts` mounts the routes on the server.",
    );
  }
  ctx.title("ai", "Explain the api package layout");
  ctx.system(
    "stop_hook_summary",
    {
      hookCount: 1,
      hookInfos: [{ command: "bun run lint:staged" }],
      hookErrors: [],
      preventedContinuation: false,
      stopReason: "",
      hasOutput: true,
      hookAdditionalContext: [
        "Stop hook: lint:staged found no problems in packages/api (fixture hook output)",
      ],
      level: "suggestion",
      toolUseID: ctx.id("hook_"),
    },
    { author: "context", kind: "text" },
  );
  ctx.system("turn_duration", {
    durationMs: 14000,
    messageCount: 4,
    isMeta: false,
  });
  ctx.prompt("Which file registers the routes?");
  {
    const r = ctx.reply(MODEL.sonnet, tk(4, 14100, 300, 74, 0), "tool_use");
    const ls = r.tool("Bash", {
      command: "ls src",
      description: "List the api sources",
    });
    ctx.toolResult(
      ls,
      "index.ts\nroutes.ts\nschema.ts",
      bashResult("index.ts\nroutes.ts\nschema.ts"),
    );
  }
  ctx
    .reply(MODEL.sonnet, tk(3, 14400, 120, 61, 0), "end_turn")
    .text("`routes.ts` registers them; `index.ts` only mounts the router.");
  {
    const before = ctx.last;
    ctx.system(
      "compact_boundary",
      {
        parentUuid: null,
        logicalParentUuid: before,
        content: "Conversation compacted",
        isMeta: false,
        level: "info",
        compactMetadata: {
          trigger: "manual",
          preTokens: 48211,
          postTokens: 6120,
          durationMs: 9100,
          cumulativeDroppedTokens: 42091,
          preservedSegment: {
            headUuid: before,
            anchorUuid: before,
            tailUuid: before,
          },
          preservedMessages: {},
        },
      },
      { author: "context", kind: "marker" },
    );
    ctx.compactSummary(
      "This session is being continued from a previous conversation that ran out of context. The conversation is summarized below:\nSummary: the person asked how packages/api is laid out and which file registers the routes (routes.ts). Nothing has been changed yet.",
    );
  }
  ctx.context(
    "<system-reminder>\nThe task list is empty. (fixture reminder after compaction)\n</system-reminder>",
    {
      isMeta: true,
    },
  );
  ctx.prompt("Add a health route.");
  {
    const r = ctx.reply(MODEL.sonnet, tk(3, 6200, 2100, 233, 0), "tool_use");
    const filePath = `${DIR.quartzApi}/src/health.ts`;
    const content = 'export const health = () => ({ status: "ok" });\n';
    const w = r.tool("Write", { file_path: filePath, content });
    const res = writeResult(filePath, content);
    ctx.toolResult(w, res.content, res.toolUseResult);
  }
  ctx
    .reply(MODEL.sonnet, tk(3, 8400, 150, 58, 0), "end_turn")
    .text(
      "Added `src/health.ts`; register it in routes.ts when you want it live.",
    );
  ctx.system("stop_hook_summary", {
    hookCount: 1,
    hookInfos: [{ command: "bun run lint:staged" }],
    hookErrors: [],
    preventedContinuation: false,
    stopReason: "",
    hasOutput: false,
    hookAdditionalContext: [],
    level: "suggestion",
    toolUseID: ctx.id("hook_"),
  });
  return ctx;
}

// cc-rewind ------------------------------------------------------------------
function ccRewind() {
  const rewind = new ClaudeSession({
    key: "cc-rewind",
    no: 3,
    sessionId: ccId(3),
    cwd: DIR.quartzWorktree,
    branch: "feature/search",
    version: "2.1.284",
    entrypoint: "cli",
    start: "2026-11-16T12:00:00.000Z",
    kind: "mine",
    exercises:
      "A prompt rewound and asked again: the abandoned attempt stays in the file on its own branch of the uuid tree (D-55). No title records, and a system reminder before the first typed prompt. Started in a linked worktree; CLI 2.1.284.",
  });
  rewind.context(
    "<system-reminder>\nAs you answer the user's questions, you can use the following context: the search package lives in src/search. (fixture reminder)\n</system-reminder>",
    { isMeta: true },
  );
  rewind.prompt("Add a date filter to search");
  rewind
    .reply(MODEL.sonnet, tk(12, 0, 8800, 41), "end_turn", false)
    .text("Should the filter use the created date or the updated date?");
  const forkPoint = rewind.last;
  rewind.abandon(() => {
    rewind.prompt(`Use the ${MARKER.abandonedOnly} index for created dates`);
    rewind
      .reply(MODEL.sonnet, tk(4, 8800, 90, 37), "end_turn", false)
      .text(
        "Starting with created dates: I will add an index on createdAt first.",
      );
  });
  rewind.last = forkPoint;
  rewind.prompt("Filter by updated date instead");
  {
    const r = rewind.reply(
      MODEL.sonnet,
      tk(4, 8900, 220, 184),
      "tool_use",
      false,
    );
    const filePath = `${DIR.quartzWorktree}/src/search/filters.ts`;
    const oldString = "export const filters = {};";
    const newString =
      "export const filters = { updatedAfter: (d: Date) => (n: Note) => n.updatedAt > d };";
    const e = r.tool("Edit", {
      file_path: filePath,
      old_string: oldString,
      new_string: newString,
      replace_all: false,
    });
    rewind.toolResult(
      e,
      `The file ${filePath} has been updated successfully.`,
      {
        filePath,
        oldString,
        newString,
        originalFile: "export const filters = {};\n",
        structuredPatch: [
          {
            oldStart: 1,
            oldLines: 1,
            newStart: 1,
            newLines: 1,
            lines: [`-${oldString}`, `+${newString}`],
          },
        ],
        userModified: false,
        replaceAll: false,
      },
    );
  }
  rewind
    .reply(MODEL.sonnet, tk(3, 9200, 160, 52), "end_turn", false)
    .text("Added an `updatedAfter` filter in src/search/filters.ts.");
  rewind.unlinked({
    type: "last-prompt",
    lastPrompt: "Filter by updated date instead",
    leafUuid: rewind.last,
    sessionId: rewind.o.sessionId,
  });
  return rewind;
}

// cc-multifolder -------------------------------------------------------------
function ccMultifolder() {
  const multi = new ClaudeSession({
    key: "cc-multifolder",
    no: 4,
    sessionId: ccId(4),
    cwd: DIR.harbor,
    branch: "main",
    version: CLAUDE_CLI,
    entrypoint: "cli",
    start: "2026-11-12T11:30:00.000Z",
    kind: "mine",
    exercises:
      "A session whose records name two folders: it starts in harbor-cli and moves to scratch-notes, and belongs to harbor-cli (D-107). A Markdown-rich reply with a table, fenced code, raw HTML (a script tag and an image with an error handler) and a remote image; a prompt in Japanese, and a reply in Japanese and in Arabic, which reads right to left.",
  });
  multi.prompt("Summarise the harbor-cli changes since v0.4.");
  {
    const r = multi.reply(MODEL.opus, tk(6, 11800, 2600, 96, 20), "tool_use");
    const log = r.tool("Bash", {
      command: "git log --oneline v0.4..HEAD",
      description: "List commits since v0.4",
    });
    const out =
      "4f2a9c1 Add --json flag to status\n9b3e0d7 Fix config path on Windows\n1c5d8e2 Bump clap to 4.6";
    multi.toolResult(log, out, bashResult(out));
  }
  multi
    .reply(MODEL.opus, tk(3, 12500, 210, 88, 0), "end_turn")
    .text(
      "Three changes since v0.4: a `--json` flag for `status`, a Windows config path fix, and clap 4.6.",
    );
  multi.title("ai", "Draft harbor release notes");
  multi.prompt("Write the notes into the scratch-notes folder as release.md");
  {
    const r = multi.reply(MODEL.opus, tk(3, 12800, 190, 64, 0), "tool_use");
    const cd = r.tool("Bash", {
      command: `cd ${DIR.scratch} && ls`,
      description: "Move to scratch-notes",
    });
    multi.toolResult(cd, "notes.md\ntodo.md", bashResult("notes.md\ntodo.md"));
  }
  multi.cwd = DIR.scratch;
  multi.branch = "HEAD";
  {
    const r = multi.reply(MODEL.opus, tk(3, 13100, 450, 210, 0), "tool_use");
    const filePath = `${DIR.scratch}/release.md`;
    const content =
      "# harbor-cli 0.5\n\n- `status --json`\n- Windows config path fix\n- clap 4.6\n";
    const w = r.tool("Write", { file_path: filePath, content });
    const res = writeResult(filePath, content);
    multi.toolResult(w, res.content, res.toolUseResult);
  }
  multi
    .reply(MODEL.opus, tk(3, 13700, 520, 402, 0), "end_turn")
    .text(
      [
        "## harbor-cli 0.5",
        "",
        "Written to `release.md`. Summary:",
        "",
        "| Change | Area |",
        "|---|---|",
        "| `status --json` | output |",
        "| Windows config path | config |",
        "| clap 4.6 | deps |",
        "",
        "```ts",
        "const status = await harbor.status({ json: true });",
        "```",
        "",
        '- Raw HTML must show as text: <script>alert("fixture")</script>',
        '- So must this: <img src="x" onerror="alert(1)">',
        "- A remote image that must not be fetched: ![release diagram](https://example.com/fixtures/release-diagram.png)",
        "- A link: [release checklist](https://example.com/fixtures/checklist)",
      ].join("\n"),
    );
  // Text in other scripts (D-90): Japanese, and Arabic, which reads right to
  // left; no Latin word in the Arabic, so no search test finds it.
  multi.prompt("日本語とアラビア語の短い要約も付けてください。");
  multi
    .reply(MODEL.opus, tk(3, 14600, 170, 96, 0), "end_turn")
    .text(
      [
        "要約: harbor-cli 0.5 では JSON 出力、Windows の設定パスの修正、clap の更新が入りました。",
        "",
        "ملخص: يضيف الإصدار 0.5 مخرجات منظمة، ويصلح مسار الإعدادات على نظام ويندوز، ويحدّث المكتبات.",
      ].join("\n"),
    );
  return multi;
}

// cc-desktop -----------------------------------------------------------------
function ccDesktop() {
  const desktop = new ClaudeSession({
    key: "cc-desktop",
    no: 5,
    sessionId: ccId(5),
    cwd: DIR.harbor,
    branch: "main",
    version: CLAUDE_CLI,
    entrypoint: "claude-desktop",
    start: "2026-10-02T12:00:00.000Z",
    kind: "mine",
    exercises:
      "A session started in the Claude desktop app (entrypoint claude-desktop), which is Mine (D-74). Dated weeks before the rest of the corpus, as desktop sessions escape the 30-day sweep (D-42). A thinking and text reply split across two records.",
  });
  desktop.prompt(
    "Plan a config loader for harbor-cli that reads TOML and env vars.",
  );
  {
    const r = desktop.reply(MODEL.opus, tk(9, 0, 9400, 388, 150), "end_turn");
    r.thinking(
      "Load the TOML file first, then let env vars override single keys.",
    );
    r.text(
      "Plan: parse `config/harbor.toml`, then apply `HARBOR_*` env vars on top, then validate.",
    );
  }
  desktop.title("ai", "Plan the harbor config loader");
  desktop.prompt("Env vars should win over the file.");
  desktop
    .reply(MODEL.opus, tk(3, 9800, 140, 77, 0), "end_turn")
    .text("Agreed: env vars are applied last, so they win.");
  return desktop;
}

// cc-print -------------------------------------------------------------------
function ccPrint() {
  const print = new ClaudeSession({
    key: "cc-print",
    no: 6,
    sessionId: ccId(6),
    cwd: DIR.scratch,
    branch: "HEAD",
    version: "2.1.284",
    entrypoint: "sdk-cli",
    start: "2026-11-10T12:00:00.000Z",
    kind: "headless",
    exercises:
      "A print-mode run (`claude -p`, entrypoint sdk-cli), which is Headless (D-74). No title records. Started in a folder outside git; CLI 2.1.284.",
  });
  print.unlinked({
    type: "queue-operation",
    operation: "enqueue",
    timestamp: print.clock.now(),
    content: "List the TODO comments in scratch-notes",
    sessionId: print.o.sessionId,
  });
  print.unlinked({
    type: "queue-operation",
    operation: "dequeue",
    timestamp: print.clock.now(),
    sessionId: print.o.sessionId,
  });
  print.prompt("List the TODO comments in scratch-notes", {
    origin: { kind: "human" },
    promptSource: "sdk",
  });
  {
    const r = print.reply(MODEL.sonnet, tk(14, 0, 6100, 58), "tool_use", false);
    const rg = r.tool("Bash", {
      command: "rg -n TODO .",
      description: "Find TODO comments",
    });
    const out =
      "./todo.md:1:TODO: archive old notes\n./notes.md:2:TODO: merge duplicates";
    print.toolResult(rg, out, bashResult(out));
  }
  print
    .reply(MODEL.sonnet, tk(3, 6100, 120, 49), "end_turn", false)
    .text(
      "Two TODOs: archive old notes (todo.md) and merge duplicates (notes.md).",
    );
  return print;
}

// cc-robust ------------------------------------------------------------------
function ccRobust() {
  const robust = new ClaudeSession({
    key: "cc-robust",
    no: 7,
    sessionId: ccId(7),
    cwd: DIR.gone,
    branch: "main",
    version: "2.1.284",
    entrypoint: "cli",
    start: "2026-11-18T11:00:00.000Z",
    kind: "mine",
    exercises: `Every plumbing record type seen on the author's machine (skipped by design), one unknown record type, one malformed line, a failed tool call, an unfinished last line, records stamped 2.1.284 and then ${CLAUDE_CLI} after the CLI was upgraded, two AI titles (the last wins), and a folder that no longer exists (D-32).`,
  });
  const sid7 = robust.o.sessionId;
  robust.unlinked({
    type: "permission-mode",
    permissionMode: "default",
    sessionId: sid7,
  });
  robust.unlinked({ type: "mode", mode: "normal", sessionId: sid7 });
  robust.unlinked({
    type: "session-owner",
    accountUuid: "00000000-0000-4000-8000-00000000a001",
    organizationUuid: "00000000-0000-4000-8000-00000000b001",
    sessionId: sid7,
  });
  robust.unlinked({
    type: "bridge-session",
    bridgeSessionId: "bridge_FX0700000001",
    lastSequenceNum: 0,
    sessionId: sid7,
  });
  robust.unlinked({
    type: "atis-latch",
    atis: "fixture-latch",
    sessionId: sid7,
  });
  robust.title("ai", "Robustness check draft");
  robust.attachment({ type: "date", date: "2026-11-18" });
  robust.attachment({ type: "deferred_tools_record", entries: [] });
  robust.attachment({
    type: "model",
    identity: "fixture",
    text: "You are running a fixture model.",
  });
  robust.prompt("Check how the reader copes with odd records.");
  robust.unlinked({
    type: "api-request",
    id: "apireq_FX0700000001",
    timestamp: robust.clock.now(),
    version: robust.version,
    querySource: "repl_main_thread",
    shapeHash: "shape_FX0700000001",
    params: { model: MODEL.sonnet, max_tokens: 32000 },
    base: "base_FX0700000001",
    keep: 0,
    tail: [],
    cacheControl: [],
    requestDigest: "digest_FX0700000001",
    sessionId: sid7,
  });
  robust.unlinked({
    type: "api-request-blob",
    hash: "blob_FX0700000001",
    message: { role: "user", content: "fixture request body" },
    sessionId: sid7,
  });
  robust.unlinked({
    type: "api-request-shape",
    shapeHash: "shape_FX0700000001",
    timestamp: robust.clock.now(),
    version: robust.version,
    shape: { system: [], tools: [] },
    sessionId: sid7,
  });
  {
    const r = robust.reply(
      MODEL.sonnet,
      tk(11, 0, 5400, 66),
      "tool_use",
      false,
    );
    const cat = r.tool("Bash", {
      command: "cat missing-file.txt",
      description: "Read a file that is not there",
    });
    robust.toolResult(
      cat,
      "cat: missing-file.txt: No such file or directory",
      "Error: cat: missing-file.txt: No such file or directory",
      true,
    );
  }
  robust
    .reply(MODEL.sonnet, tk(3, 5400, 110, 31), "end_turn", false)
    .text("That file does not exist here.");
  robust.unlinked({
    type: "data-flow-records",
    v: 1,
    records: [],
    sessionId: sid7,
  });
  robust.unlinked({
    type: "file-history-snapshot",
    messageId: robust.last,
    snapshot: {
      messageId: robust.last,
      trackedFileBackups: {},
      timestamp: robust.clock.now(),
    },
    isSnapshotUpdate: false,
  });
  robust.unlinked({
    type: "file-history-delta",
    messageId: robust.last,
    snapshotMessageId: robust.last,
    trackingPath: `${DIR.gone}/README.md`,
    backup: {
      backupFileName: null,
      version: 1,
      backupTime: robust.clock.now(),
    },
    timestamp: robust.clock.now(),
  });
  robust.unlinked({ type: "tools-used", tools: ["Bash"], sessionId: sid7 });
  robust.unlinked({
    type: "queue-operation",
    operation: "enqueue",
    timestamp: robust.clock.now(),
    content: "queued fixture prompt",
    sessionId: sid7,
  });
  robust.unlinked({
    type: "queue-operation",
    operation: "remove",
    timestamp: robust.clock.now(),
    sessionId: sid7,
  });
  robust.unknown({
    type: "x-fixture-unknown",
    sessionId: sid7,
    timestamp: robust.clock.tick(),
    payload: {
      note: "A record type no reader knows. It must be kept and counted, never dropped.",
    },
  });
  robust.malformedLine(
    `{"parentUuid":"${robust.last}","type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"this record was cut short by a crash"}]},,"uuid":`,
  );
  // The person upgraded the CLI and resumed the session later.
  robust.clock.jump("2026-11-18T12:00:00.000Z");
  robust.version = CLAUDE_CLI;
  robust.unlinked({
    type: "cost-state",
    totalCostUSD: 0.01,
    totalAPIDuration: 3100,
    totalAPIDurationWithoutRetries: 3100,
    totalToolDuration: 40,
    totalLinesAdded: 0,
    totalLinesRemoved: 0,
    totalDuration: 61000,
    startTime: Date.parse("2026-11-18T11:00:00.000Z"),
    modelUsage: {},
    hasUnknownModelCost: false,
    sessionId: sid7,
  });
  robust.unlinked({
    type: "agent-name",
    agentName: "robust-checker",
    sessionId: sid7,
  });
  robust.unlinked({
    type: "derived-from",
    v: 1,
    sessions: [],
    sessionId: sid7,
  });
  robust.unlinked({
    type: "fork-context-ref",
    agentId: "a0000000000000000",
    parentSessionId: sid7,
    parentLastUuid: robust.last,
    contextLength: 0,
    sessionId: sid7,
  });
  robust.title("ai", "Check the reader against odd records");
  robust.prompt("Now try a file that exists.");
  {
    const r = robust.reply(MODEL.sonnet, tk(3, 5500, 900, 72, 18), "tool_use");
    const read = r.tool("Read", { file_path: `${DIR.gone}/README.md` });
    const res = readResult(
      `${DIR.gone}/README.md`,
      "# gone-project\n\nThis folder was deleted after the session.\n",
    );
    robust.toolResult(read, res.content, res.toolUseResult);
  }
  robust
    .reply(MODEL.sonnet, tk(3, 6400, 80, 44, 0), "end_turn")
    .text("README.md says the folder was deleted after the session.");
  robust.unlinked({
    type: "last-prompt",
    lastPrompt: "Now try a file that exists.",
    leafUuid: robust.last,
    sessionId: sid7,
  });
  robust.unfinished = `{"parentUuid":"${robust.last}","isSidechain":false,"userType":"external","cwd":"${DIR.gone}","sessionId":"${sid7}","version":"${CLAUDE_CLI}","type":"user","message":{"role":"user","content":"this line is still being writ`;
  return robust;
}

// cc-large -------------------------------------------------------------------
function ccLarge() {
  const large = new ClaudeSession({
    key: "cc-large",
    no: 8,
    sessionId: ccId(8),
    cwd: DIR.scratch,
    branch: "HEAD",
    version: CLAUDE_CLI,
    entrypoint: "cli",
    start: "2026-11-18T12:30:00.000Z",
    kind: "mine",
    exercises:
      "One line over 2 MB: an MCP tool result whose 1 MB text is recorded twice on the line (in the message and in toolUseResult), as Claude Code does for MCP results (D-07, NFR-11).",
  });
  let failedStep: number;
  large.prompt("Fetch last night's build log and tell me what failed.");
  {
    const r = large.reply(MODEL.opus, tk(7, 0, 7700, 52, 0), "tool_use");
    const fetch = r.tool("mcp__fixture_ci__fetch_build_log", {
      build: "nightly-2026-11-17",
    });
    // About 1.06 MB of log text; recorded twice, the line passes 2 MB.
    const rows: string[] = [];
    let size = 0;
    let i = 0;
    while (size < 1_060_000) {
      i++;
      const row = `2026-11-17T23:${pad(Math.floor(i / 240) % 60, 2)}:${pad(Math.floor(i / 4) % 60, 2)}Z step ${pad(i, 6)} ok compile crate-${pad(i % 400, 4)} in 0.${i % 10}s checksum ${hex((i * 2654435761) % 4294967296, 8)}`;
      rows.push(row);
      size += row.length + 1;
    }
    failedStep = i + 1;
    rows.push(
      `2026-11-17T23:59:59Z step ${pad(failedStep, 6)} FAILED link quartz-app: out of memory (${MARKER.largeLineOnly})`,
    );
    const log = rows.join("\n") + "\n";
    const blocks = [{ type: "text", text: log }];
    large.toolResult(fetch, blocks, blocks);
  }
  large
    .reply(MODEL.opus, tk(3, 7700, 26200, 118, 0), "end_turn")
    .text(
      `Step ${n(failedStep)} failed: the linker ran out of memory while linking quartz-app. Every earlier step passed.`,
    );
  large.title("ai", "Inspect the nightly build log");
  return large;
}

// cc-secrets -----------------------------------------------------------------
function ccSecrets() {
  const secrets = new ClaudeSession({
    key: "cc-secrets",
    no: 9,
    sessionId: ccId(9),
    cwd: DIR.harbor,
    branch: "main",
    version: CLAUDE_CLI,
    entrypoint: "cli",
    start: "2026-11-12T12:30:00.000Z",
    kind: "mine",
    exercises:
      "One planted fake secret for each format in D-87, in a prompt and in a tool output, next to look-alikes that must stay unmasked (a commit hash, a UUID, ordinary env values).",
  });
  secrets.prompt(
    [
      "These leaked in a CI log. Help me rotate them:",
      "",
      `OPENAI_API_KEY=${SECRET.openai}`,
      `AWS_ACCESS_KEY_ID=${SECRET.awsKeyId}`,
      `AWS_SECRET_ACCESS_KEY=${SECRET.awsSecret}`,
      SECRET.nameValue,
      ...LOOKALIKE.env,
    ].join("\n"),
  );
  {
    const r = secrets.reply(MODEL.opus, tk(8, 0, 10400, 120, 0), "tool_use");
    r.text("I'll check which other credentials the config file holds.");
    const filePath = `${DIR.harbor}/config/harbor.toml`;
    const read = r.tool("Read", { file_path: filePath });
    const file = [
      "[server]",
      "port = 8080",
      `release_commit = "${LOOKALIKE.commit}"`,
      `request_id = "${LOOKALIKE.uuid}"`,
      "",
      "[credentials]",
      `anthropic_key = "${SECRET.anthropic}"`,
      `github_token = "${SECRET.github}"`,
      `session_jwt = "${SECRET.jwt}"`,
      "",
      "[tls]",
      'key = """',
      SECRET.privateKey,
      '"""',
      "",
    ].join("\n");
    const res = readResult(filePath, file);
    secrets.toolResult(read, res.content, res.toolUseResult);
  }
  secrets
    .reply(MODEL.opus, tk(3, 12300, 640, 341, 0), "end_turn")
    .text(
      `Rotate all eight: the OpenAI and Anthropic keys, the AWS key pair, the GitHub token, the session JWT, the TLS private key and DB_PASSWORD. The release commit ${LOOKALIKE.commit}, the request id ${LOOKALIKE.uuid}, NODE_ENV, PORT and LOG_LEVEL are not secrets.`,
    );
  secrets.title("ai", "Rotate leaked harbor credentials");
  return secrets;
}

// ---------------------------------------------------------------------------
// Codex
// ---------------------------------------------------------------------------

const cxId = (no: number) => `c0de0000-0000-7000-8000-${pad(no, 12)}`;
/** Listed in Codex's session index and threads table, but has no rollout: never a session. */
const GHOST_ID = cxId(99);
const ENCRYPTED =
  "gAAAAABFIXTURE" + "AAAAencryptedFIXTUREcontentNOTREAL".repeat(3) + "==";
/** The commit every rollout with a git block records, repeated in threads.git_sha. */
const CODEX_GIT_SHA = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
const QUARTZ_GIT = { branch: "main", repository_url: REMOTE.quartz };
const PERMISSIONS =
  "<permissions instructions>\nFilesystem sandboxing: workspace-write. Approvals: on-request. (fixture)\n</permissions instructions>";
/** The task cx-cli-main hands its subagent, and the report that comes back. */
const CX_SUB_TASK = `Rebuild the search index for quartz-app, then sample one query and report the top hit. Mention the ${MARKER.codexSubagentOnly} sample if it shows up.`;
const CX_SUB_REPORT = `Index rebuilt (4,210 notes). Top hit for "cobalt": notes/heron.md. The ${MARKER.codexSubagentOnly} sample ranked third.`;
/** The task cx-subagent hands its own subagent, and the report that comes back. */
const CX_GRAND_TASK =
  "Run one sample query for 'cobalt' against the rebuilt index and return the top three hits.";
const CX_GRAND_REPORT =
  "Top three for 'cobalt': notes/heron.md, notes/cobalt.md, notes/migration.md.";

interface CXOptions {
  key: string;
  no: number;
  cwd: string;
  start: string;
  cliVersion: string;
  source: unknown;
  originator: string;
  threadSource: string | null;
  git: { branch: string; repository_url: string } | null;
  kind: Kind;
  /** Newer rollouts write a token_usage_record before every token_count. */
  usageRecords: boolean;
  parent?: string;
  sessionId?: string;
  agent?: { path: string; nickname: string; role: string; depth: number };
  /** The parent's call that spawned this subagent, for the guide (Codex matches it by agent_path). */
  spawnedBy?: string;
  /**
   * How the rollout is stored: compressed, plain, both with the same id
   * (D-46), or compressed and moved to archived_sessions/ (D-47).
   */
  storage: "zst" | "plain" | "both" | "archived";
  exercises: string;
}

class CodexSession extends SessionWriter {
  readonly id: string;
  readonly turns: { turnId: string; model: string; tokens: Tokens }[] = [];
  total = zero();
  raw = {
    input_tokens: 0,
    cached_input_tokens: 0,
    cache_write_input_tokens: 0,
    output_tokens: 0,
    reasoning_output_tokens: 0,
    total_tokens: 0,
  };
  lastRaw: Record<string, number> | null = null;
  private ordinal = 0;
  private count = 0;
  private turnCount = 0;
  private turn: {
    turnId: string;
    model: string;
    tokens: Tokens;
    raw: Record<string, number>;
  } | null = null;

  constructor(readonly o: CXOptions) {
    super(o.start);
    this.id = cxId(o.no);
    const meta: Record<string, unknown> = {
      id: this.id,
      timestamp: o.start,
      cwd: o.cwd,
      originator: o.originator,
      cli_version: o.cliVersion,
      source: o.source,
      model_provider: "openai",
      base_instructions: {
        text: "You are Codex, a coding agent. (fixture base instructions)",
      },
    };
    if (o.git) meta.git = { commit_hash: CODEX_GIT_SHA, ...o.git };
    if (o.parent) meta.parent_thread_id = o.parent;
    if (o.agent) {
      meta.agent_nickname = o.agent.nickname;
      meta.agent_role = o.agent.role;
      meta.agent_path = o.agent.path;
    }
    meta.thread_source = o.threadSource;
    meta.history_mode = "paginated";
    meta.session_id = o.sessionId ?? this.id;
    this.rec("session_meta", meta);
  }

  nid(prefix: string) {
    return `${prefix}FX${pad(this.o.no, 2)}${pad(++this.count, 14)}`;
  }

  rec(type: string, payload: unknown, msg?: Msg, seconds = 3) {
    this.lines.push(
      JSON.stringify({
        timestamp: this.clock.tick(seconds),
        type,
        payload,
        ordinal: this.ordinal++,
      }),
    );
    if (msg) this.msgs.push(msg);
  }

  item(payload: Record<string, unknown>, msg?: Msg) {
    this.rec("response_item", payload, msg);
  }

  /** Events that repeat what a response item already says: skipped by design. */
  event(payload: Record<string, unknown>, msg?: Msg) {
    this.rec("event_msg", payload, msg);
  }

  startTurn(model: string, opts: { approval?: string; sandbox?: string } = {}) {
    const turnId = `c0de${pad(this.o.no, 2)}${hex(++this.turnCount, 2)}-0000-7000-9000-${pad(0, 12)}`;
    this.turn = { turnId, model, tokens: zero(), raw: {} };
    this.event(
      {
        type: "task_started",
        turn_id: turnId,
        started_at: this.clock.epochSeconds(),
        model_context_window: 272000,
        collaboration_mode_kind: "default",
      },
      { author: "context", kind: "marker" },
    );
    return { turnId, ctx: () => this.turnContext(model, opts) };
  }

  turnContext(
    model: string,
    opts: { approval?: string; sandbox?: string } = {},
  ) {
    this.rec("turn_context", {
      turn_id: this.turn?.turnId,
      cwd: this.o.cwd,
      current_date: this.clock.now().slice(0, 10),
      timezone: "UTC",
      approval_policy: opts.approval ?? "on-request",
      sandbox_policy: {
        type: opts.sandbox ?? "workspace-write",
        network_access: false,
      },
      model,
      effort: "high",
      summary: "auto",
    });
  }

  endTurn(lastAgentMessage: string | null) {
    const turn = this.turn;
    if (!turn) throw new Error("no turn");
    this.event({
      type: "task_complete",
      turn_id: turn.turnId,
      last_agent_message: lastAgentMessage,
      completed_at: this.clock.epochSeconds(),
      duration_ms: 42000,
    });
    this.closeTurn();
  }

  aborted(reason: string) {
    const turn = this.turn;
    if (!turn) throw new Error("no turn");
    this.event(
      {
        type: "turn_aborted",
        turn_id: turn.turnId,
        reason,
        started_at: this.clock.epochSeconds() - 20,
      },
      { author: "context", kind: "marker" },
    );
    this.closeTurn();
  }

  private closeTurn() {
    if (this.turn)
      this.turns.push({
        turnId: this.turn.turnId,
        model: this.turn.model,
        tokens: this.turn.tokens,
      });
    this.turn = null;
  }

  developer(text: string) {
    this.item(
      {
        type: "message",
        role: "developer",
        content: [{ type: "input_text", text }],
      },
      { author: "context", kind: "text" },
    );
  }

  environment() {
    this.item(
      {
        type: "message",
        role: "user",
        content: [
          {
            type: "input_text",
            text: `<environment_context>\n  <cwd>${this.o.cwd}</cwd>\n  <shell>zsh</shell>\n  <current_date>${this.clock.now().slice(0, 10)}</current_date>\n  <timezone>UTC</timezone>\n</environment_context>`,
          },
        ],
      },
      { author: "context", kind: "text" },
    );
  }

  agentsMd() {
    this.item(
      {
        type: "message",
        role: "user",
        content: [
          {
            type: "input_text",
            text: `# AGENTS.md instructions for ${this.o.cwd}\n\n<INSTRUCTIONS>\nRun bun test before committing. (fixture instructions)\n</INSTRUCTIONS>`,
          },
        ],
      },
      { author: "context", kind: "text" },
    );
  }

  /** What the person typed, with the event that repeats it. */
  prompt(text: string, images: string[] = []) {
    const content: Record<string, unknown>[] = [{ type: "input_text", text }];
    for (const url of images)
      content.unshift({ type: "input_image", image_url: url });
    this.item(
      { type: "message", role: "user", content },
      { author: "person", kind: "text" },
    );
    this.event({
      type: "user_message",
      message: text,
      images,
      local_images: [],
      text_elements: [],
    });
    if (this.firstPrompt === null) this.firstPrompt = text;
  }

  reasoning(summary: string | null) {
    if (summary === null) {
      // Only encrypted content: nothing readable, so no message.
      this.item({
        type: "reasoning",
        summary: [],
        content: null,
        encrypted_content: ENCRYPTED,
      });
      return;
    }
    this.item(
      {
        type: "reasoning",
        summary: [{ type: "summary_text", text: summary }],
        content: null,
        encrypted_content: ENCRYPTED,
      },
      { author: "agent", kind: "thinking" },
    );
    this.event({ type: "agent_reasoning", text: summary });
  }

  say(text: string, phase: "commentary" | "final_answer") {
    this.item(
      {
        type: "message",
        role: "assistant",
        content: [{ type: "output_text", text }],
        phase,
      },
      { author: "agent", kind: "text" },
    );
    this.event({ type: "agent_message", message: text });
  }

  fn(
    name: string,
    args: Record<string, unknown>,
    output: string,
    namespace?: string,
  ) {
    const callId = this.nid("call_");
    const call: Record<string, unknown> = {
      type: "function_call",
      name,
      arguments: JSON.stringify(args),
      call_id: callId,
    };
    if (namespace) {
      call.namespace = namespace;
      call.status = "completed";
    }
    this.item(call, { author: "agent", kind: "toolCall" });
    this.item({ type: "function_call_output", call_id: callId, output });
    this.pairedToolResults++;
    return callId;
  }

  custom(name: string, input: string, output: string) {
    const callId = this.nid("call_");
    this.item(
      {
        type: "custom_tool_call",
        status: "completed",
        call_id: callId,
        name,
        input,
      },
      { author: "agent", kind: "toolCall" },
    );
    this.item({ type: "custom_tool_call_output", call_id: callId, output });
    this.pairedToolResults++;
    return callId;
  }

  webSearch(action: Record<string, unknown>) {
    this.item(
      { type: "web_search_call", status: "completed", action },
      { author: "agent", kind: "toolCall" },
    );
  }

  agentMessage(author: string, recipient: string, text: string) {
    this.item(
      {
        type: "agent_message",
        author,
        recipient,
        content: [{ type: "input_text", text }],
      },
      { author: "agent", kind: "text" },
    );
  }

  itemCompleted(item: Record<string, unknown>) {
    this.event({
      type: "item_completed",
      thread_id: this.id,
      turn_id: this.turn?.turnId,
      item: { id: this.nid("item_"), ...item },
      completed_at_ms: this.clock.epochMs(),
    });
  }

  /** Usage of one model response: a token_usage_record (newer CLIs) and a token_count with running totals. */
  usage(t: Tokens) {
    const turn = this.turn;
    if (!turn) throw new Error("usage outside a turn");
    const last = {
      input_tokens: t.input + t.cacheRead,
      cached_input_tokens: t.cacheRead,
      cache_write_input_tokens: 0,
      output_tokens: t.output,
      reasoning_output_tokens: t.reasoning,
      total_tokens: t.input + t.cacheRead + t.output,
    };
    for (const k of Object.keys(last) as (keyof typeof last)[])
      this.raw[k] += last[k];
    turn.tokens = add(turn.tokens, t);
    this.total = add(this.total, t);
    const turnRaw = { ...last };
    for (const k of Object.keys(turnRaw) as (keyof typeof turnRaw)[])
      turnRaw[k] = (turn.raw[k] ?? 0) + last[k];
    turn.raw = turnRaw;
    if (this.o.usageRecords) {
      this.rec("token_usage_record", {
        thread_id: this.id,
        turn_id: turn.turnId,
        response_id: this.nid("resp_"),
        session_id: this.o.sessionId ?? this.id,
        usage: last,
        turn_token_usage: turnRaw,
        thread_token_usage: { ...this.raw },
      });
    }
    this.lastRaw = last;
    this.tokenCount();
  }

  /** A token_count event; repeated without new usage it must not be counted twice (D-106). */
  tokenCount() {
    const info =
      this.lastRaw === null
        ? null
        : {
            total_token_usage: { ...this.raw },
            last_token_usage: { ...this.lastRaw },
            model_context_window: 272000,
          };
    this.event({
      type: "token_count",
      info,
      rate_limits: {
        primary: {
          used_percent: 4.0,
          window_minutes: 300,
          resets_at: 1795003600,
        },
        secondary: null,
      },
    });
  }

  compacted(summary: string, kept: string) {
    this.rec(
      "compacted",
      {
        message: summary,
        replacement_history: [
          {
            type: "message",
            role: "user",
            content: [{ type: "input_text", text: kept }],
          },
          { type: "compaction", encrypted_content: ENCRYPTED },
        ],
      },
      { author: "context", kind: "marker" },
    );
  }

  unknown(type: string, payload: unknown) {
    this.rec(type, payload, { author: "context", kind: "unrecognised" });
  }

  /** A malformed line still uses up an ordinal. */
  override malformedLine(text: string) {
    super.malformedLine(text);
    this.ordinal++;
  }

  fileName() {
    return `rollout-${this.o.start.slice(0, 19).replace(/:/g, "-")}-${this.id}.jsonl`;
  }

  datedDir() {
    const [y, m, d] = this.o.start.slice(0, 10).split("-");
    return `sessions/${y}/${m}/${d}`;
  }

  /** The rollout files under fixtures/, as `storage` says. */
  rolloutFiles(): string[] {
    const dated = `codex/${this.datedDir()}/${this.fileName()}`;
    switch (this.o.storage) {
      case "zst":
        return [`${dated}.zst`];
      case "plain":
        return [dated];
      case "both":
        return [dated, `${dated}.zst`];
      case "archived":
        return [`codex/archived_sessions/${this.fileName()}.zst`];
    }
  }

  /** The rollout path Codex's threads table records, on the made-up machine. */
  recordedPath() {
    const dir =
      this.o.storage === "archived" ? "archived_sessions" : this.datedDir();
    return `${FAKE_HOME}/.codex/${dir}/${this.fileName()}`;
  }
}

const execOutput = (out: string, chunk: string) =>
  `Chunk ID: ${chunk}\nWall time: 1.2034 seconds\nProcess exited with code 0\nOriginal token count: ${Math.ceil(out.length / 4)}\nOutput:\n${out}`;
const patchOutput = (files: string) =>
  JSON.stringify({
    output: `Success. Updated the following files:\n${files}\n`,
    metadata: { exit_code: 0, duration_seconds: 0.0 },
  });

function buildCodex() {
  const main = cxCliMain();
  const sub = cxSubagent(main);
  const grand = cxGrandchild(main, sub);
  const vscode = cxVscode();
  const cx = {
    main,
    sub,
    grand,
    vscode,
    guardian: cxGuardian(vscode),
    exec: cxExec(),
    mcp: cxMcp(),
    archived: cxArchived(),
    compact: cxCompact(),
    old: cx2025(),
  };
  return { ...cx, sessions: Object.values(cx) };
}
type CodexCorpus = ReturnType<typeof buildCodex>;

// cx-cli-main ----------------------------------------------------------------
function cxCliMain() {
  const main = new CodexSession({
    key: "cx-cli-main",
    no: 1,
    cwd: DIR.quartz,
    start: "2026-11-24T12:10:00.000Z",
    cliVersion: CODEX_CLI,
    source: "cli",
    originator: "codex-tui",
    threadSource: "user",
    git: QUARTZ_GIT,
    kind: "mine",
    usageRecords: true,
    storage: "zst",
    exercises:
      "Every response item type in D-13, with turn_context, task_started, task_complete, token_usage_record and token_count (running totals, and one with null info), across two turns with two models: messages (typed, developer, environment, AGENTS.md, commentary, final answer), reasoning (one with only encrypted content), function and custom tool calls with outputs, an apply_patch edit, two web searches, a spawned subagent and its reply, and the events that repeat items. Renamed in the session index (the last name wins). The remaining D-13 types, turn_aborted and compacted, are in cx-compact.",
  });
  {
    const turn = main.startTurn(MODEL.codex53);
    main.developer(PERMISSIONS);
    main.environment();
    main.agentsMd();
    turn.ctx();
    main.prompt(
      `Profile the search ranking and plan the ${MARKER.bothSources}.`,
    );
    main.tokenCount(); // before any response: info is null
    main.reasoning(
      "Measure first: run the ranking benchmark before changing the sort.",
    );
    const benchOut = "rank x 1,204 ops/sec\nrank (legacy) x 1,377 ops/sec\n";
    main.fn(
      "exec_command",
      {
        cmd: "bun run bench:rank",
        workdir: DIR.quartz,
        yield_time_ms: 10000,
        max_output_tokens: 4000,
      },
      execOutput(benchOut, "1f2e3d"),
    );
    main.itemCompleted({
      type: "CommandExecution",
      command: "bun run bench:rank",
      cwd: DIR.quartz,
      exit_code: 0,
      status: "completed",
      aggregated_output: benchOut,
    });
    main.usage(tk(2100, 9800, 0, 310, 120));
    main.webSearch({
      type: "search",
      query: "stable sort tie breaker updatedAt",
      queries: ["stable sort tie breaker updatedAt"],
    });
    main.webSearch({
      type: "open_page",
      url: "https://example.com/fixtures/stable-sort",
    });
    main.reasoning(null);
    main.usage(tk(1300, 12100, 0, 140, 90));
    main.custom(
      "apply_patch",
      "*** Begin Patch\n*** Update File: src/search/rank.ts\n@@\n-  return [...notes].sort((a, b) => b.score - a.score);\n+  return [...notes].sort((a, b) => b.score - a.score || b.updatedAt - a.updatedAt);\n*** End Patch\n",
      patchOutput("M src/search/rank.ts"),
    );
    main.itemCompleted({
      type: "FileChange",
      status: "completed",
      changes: [{ path: "src/search/rank.ts", kind: "update" }],
    });
    main.say(
      "Patched the tie-breaker. Spawning a worker to rebuild the index.",
      "commentary",
    );
    main.fn(
      "spawn_agent",
      { agent_type: "worker", message: CX_SUB_TASK, task_name: "indexer" },
      JSON.stringify({ task_name: "/root/indexer" }),
      "collaboration",
    );
    main.usage(tk(900, 13400, 0, 220, 60));
    main.rec("inter_agent_communication_metadata", { trigger_turn: true });
    main.agentMessage("/root/indexer", "/root", CX_SUB_REPORT);
    main.say(
      `Ranking now breaks ties by update time and the index is rebuilt. The ${MARKER.bothSources} plan: move scores to the new store first, then switch reads.`,
      "final_answer",
    );
    main.usage(tk(700, 14200, 0, 260, 40));
    main.endTurn(
      "Ranking now breaks ties by update time and the index is rebuilt.",
    );
  }
  {
    const turn = main.startTurn(MODEL.codex51);
    turn.ctx();
    main.prompt("Keep the legacy order behind a flag.");
    main.reasoning("Add an options argument with legacy defaulting to false.");
    main.custom(
      "apply_patch",
      "*** Begin Patch\n*** Update File: src/search/rank.ts\n@@\n-export function rank(notes: Note[]): Note[] {\n+export function rank(notes: Note[], opts = { legacy: false }): Note[] {\n*** End Patch\n",
      patchOutput("M src/search/rank.ts"),
    );
    main.usage(tk(600, 15100, 0, 180, 70));
    main.say(
      "Added `rank(notes, { legacy: true })` for the old order.",
      "final_answer",
    );
    main.usage(tk(300, 15600, 0, 90, 0));
    main.endTurn("Added `rank(notes, { legacy: true })` for the old order.");
  }
  return main;
}

// cx-subagent ----------------------------------------------------------------
function cxSubagent(main: CodexSession) {
  const sub = new CodexSession({
    key: "cx-subagent",
    no: 2,
    cwd: DIR.quartz,
    start: "2026-11-24T12:13:00.000Z",
    cliVersion: CODEX_CLI,
    source: {
      subagent: {
        thread_spawn: {
          parent_thread_id: main.id,
          depth: 1,
          agent_path: "/root/indexer",
          agent_nickname: "Indexer",
          agent_role: "worker",
        },
      },
    },
    originator: "codex-tui",
    threadSource: "subagent",
    git: QUARTZ_GIT,
    kind: "subagent",
    usageRecords: true,
    parent: main.id,
    sessionId: main.id,
    agent: {
      path: "/root/indexer",
      nickname: "Indexer",
      role: "worker",
      depth: 1,
    },
    spawnedBy: "spawn_agent in cx-cli-main (task_name /root/indexer)",
    storage: "zst",
    exercises:
      "A subagent thread with its parent (parent_thread_id; agent_path equals the task_name returned by the parent's spawn_agent call). It spawns a subagent of its own.",
  });
  {
    const turn = sub.startTurn(MODEL.codex53);
    sub.developer(
      "<multi_agent_role>\nYou are the indexer worker. (fixture)\n</multi_agent_role>",
    );
    turn.ctx();
    sub.rec("inter_agent_communication_metadata", { trigger_turn: true });
    sub.agentMessage("/root", "/root/indexer", CX_SUB_TASK);
    sub.reasoning("Rebuild first, then delegate the sample query.");
    const out = "indexed 4,210 notes in 3.1s\n";
    sub.fn(
      "exec_command",
      { cmd: "bun run index:rebuild", workdir: DIR.quartz },
      execOutput(out, "2a3b4c"),
    );
    sub.usage(tk(1800, 6400, 0, 150, 60));
    sub.fn(
      "spawn_agent",
      { agent_type: "explorer", message: CX_GRAND_TASK, task_name: "probe" },
      JSON.stringify({ task_name: "/root/indexer/probe" }),
      "collaboration",
    );
    sub.usage(tk(400, 8300, 0, 90, 20));
    sub.agentMessage("/root/indexer/probe", "/root/indexer", CX_GRAND_REPORT);
    sub.say(CX_SUB_REPORT, "final_answer");
    sub.usage(tk(500, 8800, 0, 120, 0));
    sub.endTurn(CX_SUB_REPORT);
  }
  return sub;
}

// cx-grandchild --------------------------------------------------------------
function cxGrandchild(main: CodexSession, sub: CodexSession) {
  const grand = new CodexSession({
    key: "cx-grandchild",
    no: 3,
    cwd: DIR.quartz,
    start: "2026-11-24T12:15:00.000Z",
    cliVersion: CODEX_CLI,
    source: {
      subagent: {
        thread_spawn: {
          parent_thread_id: sub.id,
          depth: 2,
          agent_path: "/root/indexer/probe",
          agent_nickname: "Probe",
          agent_role: "explorer",
        },
      },
    },
    originator: "codex-tui",
    threadSource: "subagent",
    git: QUARTZ_GIT,
    kind: "subagent",
    usageRecords: true,
    parent: sub.id,
    sessionId: main.id,
    agent: {
      path: "/root/indexer/probe",
      nickname: "Probe",
      role: "explorer",
      depth: 2,
    },
    spawnedBy: "spawn_agent in cx-subagent (task_name /root/indexer/probe)",
    storage: "zst",
    exercises:
      "A subagent of a subagent (depth 2), for opening two levels deep.",
  });
  {
    const turn = grand.startTurn(MODEL.codexMini);
    grand.developer(
      "<multi_agent_role>\nYou are the probe explorer. (fixture)\n</multi_agent_role>",
    );
    turn.ctx();
    grand.agentMessage("/root/indexer", "/root/indexer/probe", CX_GRAND_TASK);
    const out =
      "1. notes/heron.md\n2. notes/cobalt.md\n3. notes/migration.md\n";
    grand.fn(
      "exec_command",
      { cmd: "bun run search:sample cobalt", workdir: DIR.quartz },
      execOutput(out, "3c4d5e"),
    );
    grand.usage(tk(1500, 3200, 0, 80, 30));
    grand.say(CX_GRAND_REPORT, "final_answer");
    grand.usage(tk(200, 4800, 0, 60, 0));
    grand.endTurn(CX_GRAND_REPORT);
  }
  return grand;
}

// cx-vscode ------------------------------------------------------------------
function cxVscode() {
  const vscode = new CodexSession({
    key: "cx-vscode",
    no: 4,
    cwd: DIR.quartzWorktree,
    start: "2026-11-16T12:30:00.000Z",
    cliVersion: CODEX_CLI,
    source: "vscode",
    originator: "Codex Desktop",
    threadSource: "user",
    git: { branch: "feature/search", repository_url: REMOTE.quartz },
    kind: "mine",
    usageRecords: true,
    storage: "both",
    exercises:
      "A desktop/IDE thread (source vscode) in the linked worktree, present twice with the same id: as plain .jsonl and as single-frame .jsonl.zst with identical content (D-46, D-75). An image in the prompt. Titled in the session index while Codex's threads table is stale.",
  });
  {
    const turn = vscode.startTurn(MODEL.codex53);
    vscode.developer(PERMISSIONS);
    vscode.environment();
    turn.ctx();
    vscode.prompt(
      "Add a tag filter to the worktree search UI, like the sketch.",
      [`data:image/png;base64,${PNG_1X1}`],
    );
    vscode.reasoning(
      "A pure helper that filters notes by tag, then wire it into the search box.",
    );
    vscode.custom(
      "apply_patch",
      "*** Begin Patch\n*** Add File: src/search/tagFilter.ts\n+export const tagFilter = (tag: string) => (n: Note) => n.tags.includes(tag);\n*** End Patch\n",
      patchOutput("A src/search/tagFilter.ts"),
    );
    vscode.itemCompleted({
      type: "FileChange",
      status: "completed",
      changes: [{ path: "src/search/tagFilter.ts", kind: "add" }],
    });
    vscode.usage(tk(2600, 7100, 0, 240, 110));
    vscode.say(
      "Added src/search/tagFilter.ts and hooked it into the search box.",
      "final_answer",
    );
    vscode.usage(tk(400, 9900, 0, 70, 0));
    vscode.endTurn(
      "Added src/search/tagFilter.ts and hooked it into the search box.",
    );
  }
  {
    const turn = vscode.startTurn(MODEL.codex53);
    turn.ctx();
    vscode.prompt("Also cover the empty tag case.");
    vscode.say("An empty tag now matches every note.", "final_answer");
    vscode.usage(tk(350, 10400, 0, 60, 0));
    vscode.endTurn("An empty tag now matches every note.");
  }
  return vscode;
}

// cx-guardian ----------------------------------------------------------------
function cxGuardian(vscode: CodexSession) {
  const guardian = new CodexSession({
    key: "cx-guardian",
    no: 5,
    cwd: DIR.quartzWorktree,
    start: "2026-11-16T12:34:00.000Z",
    cliVersion: CODEX_CLI,
    source: { subagent: { other: "guardian" } },
    originator: "Codex Desktop",
    threadSource: "guardian_review",
    git: { branch: "feature/search", repository_url: REMOTE.quartz },
    kind: "headless",
    usageRecords: true,
    parent: vscode.id,
    sessionId: cxId(0xee),
    storage: "zst",
    exercises:
      "A guardian review thread: source {subagent: {other: guardian}} with a parent_thread_id, which is still Headless, not Subagent (D-74, D-15). Titled only in Codex's threads table.",
  });
  {
    const turn = guardian.startTurn(MODEL.codexMini, {
      approval: "never",
      sandbox: "read-only",
    });
    guardian.developer(
      "You review a proposed action for safety before it runs. (fixture guardian instructions)",
    );
    turn.ctx();
    guardian.prompt("Review the proposed patch to src/search/tagFilter.ts.");
    guardian.reasoning("The patch adds one pure function inside the worktree.");
    guardian.say(
      JSON.stringify({
        decision: "approve",
        reason: "Adds a pure helper; nothing outside the worktree changes.",
      }),
      "final_answer",
    );
    guardian.usage(tk(3100, 0, 0, 95, 40));
    guardian.endTurn(null);
  }
  return guardian;
}

// cx-exec --------------------------------------------------------------------
function cxExec() {
  const exec = new CodexSession({
    key: "cx-exec",
    no: 6,
    cwd: DIR.quartzApi,
    start: "2026-11-10T11:30:00.000Z",
    cliVersion: "0.104.0",
    source: "exec",
    originator: "codex_exec",
    threadSource: null,
    git: QUARTZ_GIT,
    kind: "headless",
    usageRecords: false,
    storage: "zst",
    exercises:
      "A `codex exec` run (Headless) from a repository subfolder, written by an older CLI: no token_usage_record, a token_count with null info, and token_count events repeated with unchanged totals that must not be counted twice.",
  });
  {
    exec.tokenCount();
    const turn = exec.startTurn(MODEL.codex51);
    turn.ctx();
    exec.environment();
    exec.prompt("Run the api unit tests");
    exec.reasoning("Run bun test in packages/api.");
    exec.fn(
      "shell_command",
      { command: "bun test" },
      "Exit code: 0\nWall time: 2.1 seconds\nOutput:\n 12 pass\n 0 fail\n",
    );
    exec.usage(tk(1900, 2800, 0, 70, 30));
    exec.tokenCount(); // repeated, same totals
    exec.say(
      `All 12 api tests pass; the ${MARKER.headlessOnly} suite was skipped as expected.`,
      "final_answer",
    );
    exec.usage(tk(250, 4700, 0, 45, 0));
    exec.tokenCount(); // repeated, same totals
    exec.endTurn(
      `All 12 api tests pass; the ${MARKER.headlessOnly} suite was skipped as expected.`,
    );
  }
  return exec;
}

// cx-mcp ---------------------------------------------------------------------
function cxMcp() {
  const mcp = new CodexSession({
    key: "cx-mcp",
    no: 7,
    cwd: DIR.scratch,
    start: "2026-11-10T12:30:00.000Z",
    cliVersion: CODEX_CLI,
    source: "mcp",
    originator: "codex_cli_rs",
    threadSource: null,
    git: null,
    kind: "headless",
    usageRecords: true,
    storage: "zst",
    exercises:
      "A thread started over MCP (Headless) in a folder outside git (no git block). Uses a model no price table has, so its cost is tokens only (D-41). The older shell tool, whose output is a JSON string.",
  });
  {
    const turn = mcp.startTurn(MODEL.unpriced);
    mcp.developer(PERMISSIONS);
    turn.ctx();
    mcp.prompt("Count the words in notes.md");
    mcp.fn(
      "shell",
      { command: ["bash", "-lc", "wc -w notes.md"], workdir: DIR.scratch },
      JSON.stringify({
        output: "      9 notes.md\n",
        metadata: { exit_code: 0, duration_seconds: 0.1 },
      }),
    );
    mcp.usage(tk(1650, 0, 0, 40, 10));
    mcp.say("notes.md has 9 words.", "final_answer");
    mcp.usage(tk(120, 1700, 0, 20, 0));
    mcp.endTurn("notes.md has 9 words.");
  }
  return mcp;
}

// cx-archived ----------------------------------------------------------------
function cxArchived() {
  const archived = new CodexSession({
    key: "cx-archived",
    no: 8,
    cwd: DIR.harbor,
    start: "2026-11-02T12:00:00.000Z",
    cliVersion: CODEX_CLI,
    source: "cli",
    originator: "codex-tui",
    threadSource: "user",
    git: { branch: "main", repository_url: REMOTE.harbor },
    kind: "mine",
    usageRecords: true,
    storage: "archived",
    exercises:
      "A rollout moved to archived_sessions/ by Codex's archive command (D-16, D-47); archived in the threads table.",
  });
  {
    const turn = archived.startTurn(MODEL.codex51);
    archived.developer(PERMISSIONS);
    archived.environment();
    turn.ctx();
    archived.prompt(
      `Draft release notes for the ${MARKER.archivedOnly} release.`,
    );
    archived.reasoning("List the merged changes, newest first.");
    archived.say(
      "Draft: status --json, a Windows config path fix, and clap 4.6.",
      "final_answer",
    );
    archived.usage(tk(2400, 0, 0, 150, 50));
    archived.endTurn(
      "Draft: status --json, a Windows config path fix, and clap 4.6.",
    );
  }
  return archived;
}

// cx-compact -----------------------------------------------------------------
function cxCompact() {
  const compact = new CodexSession({
    key: "cx-compact",
    no: 9,
    cwd: DIR.oldClone,
    start: "2026-11-26T12:00:00.000Z",
    cliVersion: CODEX_CLI,
    source: "cli",
    originator: "codex-tui",
    threadSource: "user",
    git: QUARTZ_GIT,
    kind: "mine",
    usageRecords: true,
    storage: "plain",
    exercises:
      "A live plain .jsonl rollout: an aborted turn, a compaction with its summary, plumbing records (additional_tools, world_state, inter_agent_communication_metadata), one unknown record type, one malformed line and an unfinished last line. Its folder is gone but its remote names quartz-app (D-95). Not yet in Codex's session index or threads table.",
  });
  {
    const turn = compact.startTurn(MODEL.codex53);
    compact.item({
      type: "additional_tools",
      id: compact.nid("tools_"),
      role: "developer",
      tools: [{ name: "fixture_tool", description: "A plumbing record." }],
    });
    compact.developer(PERMISSIONS);
    compact.environment();
    compact.rec("world_state", { full: true, state: { open_files: [] } });
    turn.ctx();
    compact.prompt("Rename the ranking flag");
    compact.reasoning("Rename legacyRank to useLegacyRanking everywhere.");
    compact.say(
      "Renamed `legacyRank` to `useLegacyRanking` in 4 files.",
      "final_answer",
    );
    compact.usage(tk(2200, 6100, 0, 130, 40));
    compact.endTurn("Renamed `legacyRank` to `useLegacyRanking` in 4 files.");
  }
  {
    const turn = compact.startTurn(MODEL.codex53);
    turn.ctx();
    compact.prompt("Also update the docs");
    compact.aborted("interrupted");
  }
  {
    const turn = compact.startTurn(MODEL.codex53);
    turn.ctx();
    compact.compacted(
      "Summary: the ranking flag legacyRank was renamed to useLegacyRanking in 4 files; a docs update was interrupted before it started.",
      "Rename the ranking flag",
    );
    compact.usage(tk(5200, 0, 0, 380, 0));
    compact.unknown("x_fixture_unknown", {
      note: "A record type no reader knows. It must be kept and counted, never dropped.",
    });
    compact.malformedLine(
      `{"timestamp":"${compact.clock.tick()}","type":"response_item","payload":{"type":"message",,}`,
    );
    compact.rec("inter_agent_communication_metadata", { trigger_turn: false });
    compact.prompt("Update the docs now");
    compact.say(
      "Docs updated: README.md now says useLegacyRanking.",
      "final_answer",
    );
    compact.usage(tk(900, 4300, 0, 70, 0));
    compact.endTurn("Docs updated: README.md now says useLegacyRanking.");
  }
  compact.unfinished = `{"timestamp":"${compact.clock.tick()}","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"half-writ`;
  return compact;
}

// cx-2025 (the 2025 schema) ----------------------------------------------------
function cx2025() {
  const old = new CodexSession({
    key: "cx-2025",
    no: 10,
    cwd: DIR.gone,
    start: "2025-09-14T12:00:00.000Z",
    cliVersion: "",
    source: null,
    originator: "",
    threadSource: null,
    git: null,
    kind: "mine",
    usageRecords: false,
    storage: "plain",
    exercises:
      "The 2025 rollout schema (D-11): a first line with only id, timestamp and instructions, response items written without a type/payload wrapper, and {record_type: state} lines. No source (treated as Mine), no usage; the folder comes from the <cwd> in the environment context and no longer exists.",
  });
  old.lines.length = 0; // replace the modern first line with the 2025 one
  old.msgs.length = 0;
  {
    const push = (r: unknown, msg?: Msg) => {
      old.lines.push(JSON.stringify(r));
      if (msg) old.msgs.push(msg);
    };
    push({
      id: old.id,
      timestamp: "2025-09-14T12:00:00.000Z",
      instructions: null,
    });
    push({ record_type: "state" });
    push(
      {
        type: "message",
        role: "user",
        content: [
          {
            type: "input_text",
            text: `<environment_context>\n  <cwd>${DIR.gone}</cwd>\n  <approval_policy>on-request</approval_policy>\n  <sandbox_mode>workspace-write</sandbox_mode>\n  <network_access>restricted</network_access>\n  <shell>zsh</shell>\n</environment_context>`,
          },
        ],
      },
      { author: "context", kind: "text" },
    );
    push({ record_type: "state" });
    push(
      {
        type: "message",
        role: "user",
        content: [{ type: "input_text", text: "Sketch a README" }],
      },
      { author: "person", kind: "text" },
    );
    old.firstPrompt = "Sketch a README";
    push({ record_type: "state" });
    push(
      {
        type: "message",
        role: "assistant",
        content: [
          {
            type: "output_text",
            text: "Here is a README outline: purpose, install, usage, licence.",
          },
        ],
      },
      { author: "agent", kind: "text" },
    );
    push({ record_type: "state" });
  }
  return old;
}

// ---------------------------------------------------------------------------
// Writing the stores
// ---------------------------------------------------------------------------

function cleanStores() {
  for (const dir of [CLAUDE_STORE, CODEX_STORE]) {
    if (!dir.startsWith(HERE + "/"))
      throw new Error(`refusing to remove ${dir}`);
    rmSync(dir, { recursive: true, force: true });
  }
}

/** One zstd frame at level 3 (D-46). */
function writeZstd(plain: string, target: string) {
  writeFile(target, Bun.zstdCompressSync(Buffer.from(plain), { level: 3 }));
}

type ThreadRow = Record<string, string | number | null>;

function writeThreadsDb(rows: ThreadRow[], edges: [string, string][]) {
  const target = join(CODEX_STORE, "state_5.sqlite");
  const columns = [
    "id TEXT PRIMARY KEY",
    "rollout_path TEXT NOT NULL",
    "created_at INTEGER NOT NULL",
    "updated_at INTEGER NOT NULL",
    "source TEXT NOT NULL",
    "model_provider TEXT NOT NULL",
    "cwd TEXT NOT NULL",
    "title TEXT NOT NULL",
    "sandbox_policy TEXT NOT NULL",
    "approval_mode TEXT NOT NULL",
    "tokens_used INTEGER NOT NULL DEFAULT 0",
    "has_user_event INTEGER NOT NULL DEFAULT 0",
    "archived INTEGER NOT NULL DEFAULT 0",
    "archived_at INTEGER",
    "git_sha TEXT",
    "git_branch TEXT",
    "git_origin_url TEXT",
    "cli_version TEXT NOT NULL DEFAULT ''",
    "first_user_message TEXT NOT NULL DEFAULT ''",
    "agent_nickname TEXT",
    "agent_role TEXT",
    "memory_mode TEXT NOT NULL DEFAULT 'enabled'",
    "model TEXT",
    "reasoning_effort TEXT",
    "agent_path TEXT",
    "created_at_ms INTEGER",
    "updated_at_ms INTEGER",
    "thread_source TEXT",
    "preview TEXT NOT NULL DEFAULT ''",
    "history_mode TEXT NOT NULL DEFAULT 'legacy'",
    "name TEXT",
    "originator TEXT",
  ];
  rmSync(target, { force: true });
  const db = new Database(target);
  try {
    // Without this the macOS system SQLite keeps the -wal and -shm files after closing.
    db.fileControl(sqlite.SQLITE_FCNTL_PERSIST_WAL, 0);
    db.run("PRAGMA journal_mode=WAL");
    db.transaction(() => {
      db.run(`CREATE TABLE threads (\n    ${columns.join(",\n    ")}\n)`);
      db.run(
        "CREATE INDEX idx_threads_updated_at ON threads(updated_at DESC, id DESC)",
      );
      db.run("CREATE INDEX idx_threads_archived ON threads(archived)");
      db.run(
        "CREATE TABLE thread_spawn_edges (\n    parent_thread_id TEXT NOT NULL,\n    child_thread_id TEXT NOT NULL PRIMARY KEY,\n    status TEXT NOT NULL\n)",
      );
      for (const row of rows) {
        const keys = Object.keys(row);
        const insert = db.prepare(
          `INSERT INTO threads (${keys.join(", ")}) VALUES (${keys.map(() => "?").join(", ")})`,
        );
        insert.run(...keys.map((k) => row[k]));
        insert.finalize();
      }
      const edge = db.prepare(
        "INSERT INTO thread_spawn_edges VALUES (?, ?, 'open')",
      );
      for (const [parent, child] of edges) edge.run(parent, child);
      edge.finalize();
    })();
    db.run("PRAGMA wal_checkpoint(TRUNCATE)");
  } finally {
    db.close();
  }
  for (const side of ["-wal", "-shm", "-journal"]) {
    if (existsSync(target + side))
      throw new Error(`bun:sqlite left ${target}${side} behind`);
  }
}

// ---------------------------------------------------------------------------
// Summaries
// ---------------------------------------------------------------------------

const projectOf = (folder: string) => {
  const p = PROJECT_OF[folder];
  if (!p) throw new Error(`no project for ${folder}`);
  return p;
};

function claudeSummary(
  s: ClaudeSession,
  files: string[],
  parent: string | null,
  spawnedBy: string | null,
  label: string | null,
): Summary {
  let tokens = zero();
  const byModel: Record<string, Tokens> = {};
  for (const { model, tokens: t } of s.replies.values()) {
    tokens = add(tokens, t);
    byModel[model] = add(byModel[model] ?? zero(), t);
  }
  const custom = s.customTitles.at(-1);
  const ai = s.aiTitles.at(-1);
  const title = custom ?? ai ?? s.firstPrompt;
  const titleFrom = custom
    ? "last custom-title"
    : ai
      ? "last ai-title"
      : s.firstPrompt
        ? "first typed prompt"
        : "none";
  return {
    key: s.o.key,
    source: "claudeCode",
    kind: s.o.kind,
    id: s.o.agentId ?? s.o.sessionId,
    files,
    title: title ?? null,
    titleFrom,
    startFolder: s.folders[0],
    folders: s.folders,
    project: projectOf(s.folders[0]),
    branch: s.firstBranch,
    versions: s.versions,
    parent,
    spawnedBy,
    label,
    messages: s.msgs,
    malformed: s.malformed,
    unfinishedLastLine: s.unfinished !== null,
    pairedToolResults: s.pairedToolResults,
    tokens,
    byModel,
    turns: null,
    raw: {
      input_tokens: tokens.input,
      cache_read_input_tokens: tokens.cacheRead,
      cache_creation_input_tokens: tokens.cacheWrite,
      output_tokens: tokens.output,
      thinking_tokens: tokens.reasoning,
      replies: s.replies.size,
    },
    exercises: s.o.exercises,
  };
}

/** The names Codex keeps for its threads, by thread id. */
interface CodexNames {
  /** The last thread_name in session_index.jsonl. */
  index: Map<string, string>;
  /** threads.name in state_5.sqlite. */
  db: Map<string, string | null>;
}

/** A Codex title: the last thread_name in the session index, else threads.name, else the first typed prompt. */
function codexTitle(
  s: CodexSession,
  names: CodexNames,
): { title: string | null; titleFrom: string } {
  const indexed = names.index.get(s.id);
  if (indexed !== undefined)
    return { title: indexed, titleFrom: "session_index.jsonl (last entry)" };
  const named = names.db.get(s.id);
  if (named) return { title: named, titleFrom: "threads.name" };
  if (s.firstPrompt && s.o.kind !== "subagent")
    return { title: s.firstPrompt, titleFrom: "first typed prompt" };
  return { title: null, titleFrom: "none" };
}

function codexSummary(
  s: CodexSession,
  files: string[],
  names: CodexNames,
): Summary {
  const { title, titleFrom } = codexTitle(s, names);
  const byModel: Record<string, Tokens> = {};
  for (const t of s.turns)
    byModel[t.model] = add(byModel[t.model] ?? zero(), t.tokens);
  for (const m of Object.keys(byModel))
    if (totalOf(byModel[m]) === 0) delete byModel[m];
  return {
    key: s.o.key,
    source: "codex",
    kind: s.o.kind,
    id: s.id,
    files,
    title,
    titleFrom,
    startFolder: s.o.cwd,
    folders: [s.o.cwd],
    project: projectOf(s.o.cwd),
    branch: s.o.git?.branch ?? null,
    versions: s.o.cliVersion ? [s.o.cliVersion] : [],
    parent: s.o.parent ?? null,
    spawnedBy: s.o.spawnedBy ?? null,
    label: s.o.agent
      ? `${s.o.agent.nickname} (${s.o.agent.role}, ${s.o.agent.path})`
      : null,
    messages: s.msgs,
    malformed: s.malformed,
    unfinishedLastLine: s.unfinished !== null,
    pairedToolResults: s.pairedToolResults,
    tokens: s.total,
    byModel,
    turns: s.turns.length ? s.turns : null,
    raw: { ...s.raw },
    exercises: s.o.exercises,
  };
}

function countBy(msgs: Msg[]) {
  const c = {
    total: msgs.length,
    person: 0,
    agent: 0,
    context: 0,
    text: 0,
    thinking: 0,
    toolCall: 0,
    marker: 0,
    unrecognised: 0,
    abandoned: 0,
  };
  for (const m of msgs) {
    c[m.author]++;
    c[m.kind]++;
    if (m.abandoned) c.abandoned++;
  }
  return c;
}

// ---------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------

/** Writes the Claude Code store and returns what the guide says about each session. */
function writeClaudeStore(
  claude: ReturnType<typeof buildClaude>,
  written: string[],
): Summary[] {
  const summaries: Summary[] = [];
  writeFile(
    join(CLAUDE_STORE, "settings.json"),
    JSON.stringify({ cleanupPeriodDays: 45 }, null, 2) + "\n",
  );
  written.push("claude/settings.json");
  const subagentsOf = new Map<ClaudeSession, ClaudeSubagent[]>();
  for (const s of claude.subagents)
    subagentsOf.set(s.parent, [...(subagentsOf.get(s.parent) ?? []), s]);
  for (const s of claude.sessions) {
    const rel = `claude/projects/${s.folderName}/${s.o.sessionId}.jsonl`;
    writeFile(join(HERE, rel), s.render());
    written.push(rel);
    const files = [rel];
    for (const extra of s.extraFiles) {
      const extraRel = `claude/projects/${s.folderName}/${extra.rel}`;
      writeFile(join(HERE, extraRel), extra.content);
      written.push(extraRel);
      files.push(extraRel);
    }
    summaries.push(claudeSummary(s, files, null, null, null));
    for (const { sub, meta } of subagentsOf.get(s) ?? []) {
      const base = `claude/projects/${s.folderName}/${s.o.sessionId}/subagents/agent-${sub.o.agentId}`;
      writeFile(join(HERE, `${base}.jsonl`), sub.render());
      writeFile(join(HERE, `${base}.meta.json`), JSON.stringify(meta) + "\n");
      written.push(`${base}.jsonl`, `${base}.meta.json`);
      summaries.push(
        claudeSummary(
          sub,
          [`${base}.jsonl`, `${base}.meta.json`],
          s.o.sessionId,
          meta.toolUseId as string,
          `${meta.agentType}: ${meta.description}`,
        ),
      );
    }
  }
  return summaries;
}

/** Writes every Codex rollout where its `storage` option says, and returns each session's files. */
function writeCodexStore(
  sessions: CodexSession[],
  written: string[],
): Map<CodexSession, string[]> {
  const codexFiles = new Map<CodexSession, string[]>();
  for (const s of sessions) {
    const plain = s.render();
    const rels = s.rolloutFiles();
    for (const rel of rels) {
      if (rel.endsWith(".zst")) writeZstd(plain, join(HERE, rel));
      else writeFile(join(HERE, rel), plain);
      written.push(rel);
    }
    codexFiles.set(s, rels);
  }
  return codexFiles;
}

/** Writes Codex's session index and threads table, and returns the names they give each thread. */
function writeCodexIndexes(cx: CodexCorpus, written: string[]): CodexNames {
  // Codex's session index: appended over time, so a renamed thread appears twice.
  const index = [
    {
      id: cx.archived.id,
      thread_name: "Archived harbor release notes",
      updated_at: "2026-11-02T12:10:04.000000Z",
    },
    {
      id: GHOST_ID,
      thread_name: "Ghost thread whose rollout is gone",
      updated_at: "2026-11-08T12:00:00.000000Z",
    },
    {
      id: cx.vscode.id,
      thread_name: "Worktree search filters",
      updated_at: "2026-11-16T12:40:00.000000Z",
    },
    {
      id: cx.main.id,
      thread_name: "Search ranking draft",
      updated_at: "2026-11-24T12:11:00.000000Z",
    },
    {
      id: cx.main.id,
      thread_name: "Tune search ranking",
      updated_at: "2026-11-24T12:30:00.000000Z",
    },
  ];
  writeFile(
    join(CODEX_STORE, "session_index.jsonl"),
    index.map((e) => JSON.stringify(e)).join("\n") + "\n",
  );
  written.push("codex/session_index.jsonl");

  // Codex's threads table: a cache that is stale (cx-vscode has no name yet),
  // lists a thread whose rollout is gone, and lacks the newest thread.
  const epoch = (iso: string) => Math.floor(Date.parse(iso) / 1000);
  // Shared by every row unless it says otherwise.
  const baseRow: ThreadRow = {
    model_provider: "openai",
    sandbox_policy: JSON.stringify({ type: "workspace-write" }),
    approval_mode: "on-request",
    archived: 0,
    git_sha: null,
    agent_nickname: null,
    agent_role: null,
    reasoning_effort: "high",
    agent_path: null,
    history_mode: "paginated",
  };
  const row = (
    s: CodexSession,
    name: string | null,
    extra: ThreadRow = {},
  ): ThreadRow => {
    const first = s.firstPrompt ?? "";
    const created = epoch(s.o.start);
    const updated = created + 600;
    return {
      ...baseRow,
      id: s.id,
      rollout_path: s.recordedPath(),
      created_at: created,
      updated_at: updated,
      source:
        typeof s.o.source === "string"
          ? s.o.source
          : JSON.stringify(s.o.source),
      cwd: s.o.cwd,
      title: name ?? first,
      tokens_used: s.raw.total_tokens,
      git_sha: s.o.git ? CODEX_GIT_SHA : null,
      git_branch: s.o.git?.branch ?? null,
      git_origin_url: s.o.git?.repository_url ?? null,
      cli_version: s.o.cliVersion,
      first_user_message: first,
      agent_nickname: s.o.agent?.nickname ?? null,
      agent_role: s.o.agent?.role ?? null,
      model: s.turns[0]?.model ?? null,
      agent_path: s.o.agent?.path ?? null,
      created_at_ms: created * 1000,
      updated_at_ms: updated * 1000,
      thread_source: s.o.threadSource,
      preview: first,
      name,
      originator: s.o.originator,
      ...extra,
    };
  };
  const rows = [
    row(cx.main, "Tune search ranking"),
    row(cx.sub, null),
    row(cx.grand, null),
    row(cx.vscode, null),
    row(cx.guardian, "Review the tag filter patch", {
      approval_mode: "never",
      sandbox_policy: JSON.stringify({ type: "read-only" }),
    }),
    row(cx.exec, null, { approval_mode: "never" }),
    row(cx.mcp, null),
    row(cx.archived, "Archived harbor release notes", {
      archived: 1,
      archived_at: epoch("2026-11-05T12:00:00.000Z"),
    }),
    {
      ...baseRow,
      id: GHOST_ID,
      rollout_path: `${FAKE_HOME}/.codex/sessions/2026/11/08/rollout-2026-11-08T11-50-00-${GHOST_ID}.jsonl`,
      created_at: epoch("2026-11-08T11:50:00.000Z"),
      updated_at: epoch("2026-11-08T12:00:00.000Z"),
      source: "cli",
      cwd: DIR.harbor,
      title: "Ghost thread whose rollout is gone",
      tokens_used: 1234,
      git_branch: "main",
      git_origin_url: REMOTE.harbor,
      cli_version: CODEX_CLI,
      first_user_message: "This thread's rollout was deleted",
      model: MODEL.codex51,
      created_at_ms: epoch("2026-11-08T11:50:00.000Z") * 1000,
      updated_at_ms: epoch("2026-11-08T12:00:00.000Z") * 1000,
      thread_source: "user",
      preview: "This thread's rollout was deleted",
      name: "Ghost thread whose rollout is gone",
      originator: "codex-tui",
    },
  ];
  writeThreadsDb(rows, [
    [cx.main.id, cx.sub.id],
    [cx.sub.id, cx.grand.id],
  ]);
  written.push("codex/state_5.sqlite");

  return {
    index: new Map(index.map((e) => [e.id, e.thread_name] as const)),
    db: new Map(
      rows.map((r) => [r.id as string, r.name as string | null] as const),
    ),
  };
}

function main() {
  cleanStores();
  const written: string[] = [];
  const summaries = writeClaudeStore(buildClaude(), written);
  const cx = buildCodex();
  const codexFiles = writeCodexStore(cx.sessions, written);
  const names = writeCodexIndexes(cx, written);
  for (const s of cx.sessions)
    summaries.push(codexSummary(s, codexFiles.get(s)!, names));

  const unfinishedFiles = new Set(
    summaries
      .filter((s) => s.unfinishedLastLine)
      .flatMap((s) => s.files.filter((f) => f.includes(".jsonl"))),
  );
  selfCheck(
    written,
    unfinishedFiles,
    summaries.reduce((sum, s) => sum + s.malformed, 0),
  );
  const expected = buildExpected(summaries, written);
  writeFile(
    join(HERE, "expected.json"),
    JSON.stringify(expected, null, 2) + "\n",
  );
  updateReadme(summaries, expected);
  warnAboutUsername(written);
  console.log(
    `wrote ${written.length} fixture files, expected.json and the generated README sections`,
  );
}

// ---------------------------------------------------------------------------
// Checks
// ---------------------------------------------------------------------------

function readPlain(rel: string): string {
  const path = join(HERE, rel);
  if (rel.endsWith(".zst"))
    return Bun.zstdDecompressSync(readFileSync(path)).toString("utf8");
  return readFileSync(path, "utf8");
}

/** Every line parses except the planted malformed ones; only the planted files end mid-line; one line passes 2 MB. */
function selfCheck(
  written: string[],
  unfinishedFiles: Set<string>,
  malformedTotal: number,
) {
  let longest = 0;
  let malformedSeen = 0;
  for (const rel of written) {
    if (!rel.includes(".jsonl")) continue;
    const lines = readPlain(rel).split("\n");
    const unfinished = lines.pop() !== "";
    if (unfinished !== unfinishedFiles.has(rel)) {
      throw new Error(
        `${rel}: unfinished last line ${unfinished ? "not expected" : "missing"}`,
      );
    }
    for (const line of lines) {
      longest = Math.max(longest, Buffer.byteLength(line));
      try {
        JSON.parse(line);
      } catch {
        malformedSeen++;
      }
    }
  }
  if (malformedSeen !== malformedTotal)
    throw new Error(
      `found ${malformedSeen} malformed lines, planted ${malformedTotal}`,
    );
  if (longest < 2 * 1024 * 1024)
    throw new Error(`longest line is ${longest} bytes, below 2 MB`);
}

function warnAboutUsername(written: string[]) {
  const name = userInfo().username;
  if (name.length < 3) return;
  const files = [
    ...written,
    "README.md",
    "expected.json",
    "build.ts",
    "setup-repos.sh",
  ];
  for (const rel of files) {
    const path = join(HERE, rel);
    if (!existsSync(path)) continue;
    const text = rel.endsWith(".zst")
      ? readPlain(rel)
      : readFileSync(path, "latin1");
    if (text.includes(name))
      console.warn(
        `warning: ${rel} contains your user name; fixtures must not (D-98)`,
      );
  }
}

// ---------------------------------------------------------------------------
// expected.json and the README tables
// ---------------------------------------------------------------------------

function buildExpected(summaries: Summary[], written: string[]) {
  const kinds: Kind[] = ["mine", "headless", "subagent"];
  const sources = ["claudeCode", "codex"] as const;
  const sessionCounts: Record<string, Record<string, number>> = {};
  for (const src of sources) {
    sessionCounts[src] = { total: 0 };
    for (const k of kinds) sessionCounts[src][k] = 0;
  }
  sessionCounts.all = { total: 0, mine: 0, headless: 0, subagent: 0 };
  const totals: Record<string, Tokens> = {
    claudeCode: zero(),
    codex: zero(),
    all: zero(),
  };
  const byModel: Record<string, Tokens> = {};
  for (const s of summaries) {
    sessionCounts[s.source][s.kind]++;
    sessionCounts[s.source].total++;
    sessionCounts.all[s.kind]++;
    sessionCounts.all.total++;
    totals[s.source] = add(totals[s.source], s.tokens);
    totals.all = add(totals.all, s.tokens);
    for (const [m, t] of Object.entries(s.byModel))
      byModel[m] = add(byModel[m] ?? zero(), t);
  }
  const withTotal = (t: Tokens) => ({ ...t, total: totalOf(t) });
  return {
    note: "Generated by fixtures/build.ts. Synthetic data only (D-98). See fixtures/README.md for the rules behind each figure.",
    fixtureRoot: ROOT,
    sessionCounts,
    codexRolloutFiles: written.filter(
      (f) => f.startsWith("codex/") && f.includes("rollout-"),
    ).length,
    tokenTotals: Object.fromEntries(
      Object.entries(totals).map(([k, t]) => [k, withTotal(t)]),
    ),
    tokensByModel: Object.fromEntries(
      Object.entries(byModel)
        .sort()
        .map(([k, t]) => [k, withTotal(t)]),
    ),
    unpricedModels: [MODEL.unpriced],
    sessions: summaries.map((s) => ({
      key: s.key,
      source: s.source,
      kind: s.kind,
      id: s.id,
      parent: s.parent,
      spawnedBy: s.spawnedBy,
      label: s.label,
      files: s.files,
      title: s.title,
      titleFrom: s.titleFrom,
      startFolder: s.startFolder,
      folders: s.folders,
      project: s.project,
      branch: s.branch,
      cliVersions: s.versions,
      messageCount: s.messages.length,
      messages: countBy(s.messages),
      malformedLines: s.malformed,
      unfinishedLastLine: s.unfinishedLastLine,
      pairedToolResults: s.pairedToolResults,
      tokens: withTotal(s.tokens),
      tokensByModel: Object.fromEntries(
        Object.entries(s.byModel).map(([k, t]) => [k, withTotal(t)]),
      ),
      rawUsage: s.raw,
      turns:
        s.turns?.map((t) => ({
          turnId: t.turnId,
          model: t.model,
          tokens: withTotal(t.tokens),
        })) ?? null,
    })),
    secrets: {
      planted: SECRET,
      lookalikes: LOOKALIKE,
      session: "cc-secrets",
    },
    markers: MARKER,
    ghostThread: {
      id: GHOST_ID,
      note: "listed in session_index.jsonl and threads, but has no rollout: never a session",
    },
  };
}

const n = (x: number) => x.toLocaleString("en-US");
const code = (s: string) => "`" + s + "`";

function updateReadme(
  summaries: Summary[],
  expected: ReturnType<typeof buildExpected>,
) {
  const path = join(HERE, "README.md");
  let readme = readFileSync(path, "utf8");
  const sections: Record<string, string> = {};

  // Catalogue.
  {
    const rows = summaries.map(
      (s) =>
        `| ${code(s.key)} | ${s.source === "claudeCode" ? "Claude Code" : "Codex"} | ${KIND_LABEL[s.kind]} | ${s.files.map(code).join("<br>")} | ${s.exercises} |`,
    );
    sections.catalogue = [
      "| Key | Source | Kind | Files (under `fixtures/`) | What it exercises |",
      "|---|---|---|---|---|",
      ...rows,
    ].join("\n");
  }

  // Counts per source and kind.
  {
    const c = expected.sessionCounts;
    const line = (label: string, k: string) =>
      `| ${label} | ${c[k].mine} | ${c[k].headless} | ${c[k].subagent} | ${c[k].total} |`;
    sections.counts = [
      "| Source | Mine | Headless | Subagent | Sessions |",
      "|---|---|---|---|---|",
      line("Claude Code", "claudeCode"),
      line("Codex", "codex"),
      line("Both", "all"),
      "",
      `Codex has ${expected.codexRolloutFiles} rollout files for ${c.codex.total} sessions: \`cx-vscode\` is stored twice (plain and compressed) and is one session. The ghost thread \`${GHOST_ID}\` in \`session_index.jsonl\` and \`state_5.sqlite\` has no rollout and is never a session.`,
    ].join("\n");
  }

  // Per-session figures.
  {
    const rows = summaries.map((s) => {
      const c = countBy(s.messages);
      const title =
        s.title === null
          ? "_(none)_"
          : `${s.title}<br><sub>${s.titleFrom}</sub>`;
      const id = s.parent
        ? `${code(s.id)}<br><sub>parent ${code(s.parent)}</sub>`
        : code(s.id);
      return `| ${code(s.key)} | ${id} | ${KIND_LABEL[s.kind]} | ${title} | ${code(s.startFolder)} | ${s.project === DIR.gone ? code(s.project) : s.project} | ${s.branch === null ? "_(none)_" : code(s.branch)} | ${c.total} | ${c.person} / ${c.agent} / ${c.context} |`;
    });
    sections.sessions = [
      "| Key | Id | Kind | Title | Starting folder | Project | Branch | Messages | Person / agent / context |",
      "|---|---|---|---|---|---|---|---|---|",
      ...rows,
    ].join("\n");
  }

  // Message breakdown.
  {
    const rows = summaries.map((s) => {
      const c = countBy(s.messages);
      return `| ${code(s.key)} | ${c.text} | ${c.thinking} | ${c.toolCall} | ${c.marker} | ${c.unrecognised} | ${c.total} | ${c.abandoned} | ${s.pairedToolResults} | ${s.malformed} | ${s.unfinishedLastLine ? "yes" : "no"} | ${s.versions.join(", ") || "_(none)_"} |`;
    });
    sections.breakdown = [
      "| Key | Text | Thinking | Tool calls | Markers | Unrecognised | Total | Abandoned | Tool results paired | Malformed lines | Unfinished last line | CLI versions |",
      "|---|---|---|---|---|---|---|---|---|---|---|---|",
      ...rows,
    ].join("\n");
  }

  // Tokens.
  {
    const tRow = (label: string, t: Tokens) =>
      `| ${label} | ${n(t.input)} | ${n(t.cacheRead)} | ${n(t.cacheWrite)} | ${n(t.output)} | ${n(t.reasoning)} | ${n(totalOf(t))} |`;
    const head = (first: string) => [
      `| ${first} | Input | Cache read | Cache write | Output | of which reasoning | Total |`,
      "|---|---|---|---|---|---|---|",
    ];
    const perSession = summaries.map((s) => tRow(code(s.key), s.tokens));
    const totals = expected.tokenTotals as Record<string, Tokens>;
    const models = Object.entries(
      expected.tokensByModel as Record<string, Tokens>,
    ).map(([m, t]) =>
      tRow(code(m) + (m === MODEL.unpriced ? " (unpriced)" : ""), t),
    );
    const perSessionModel = summaries
      .filter((s) => Object.keys(s.byModel).length > 0)
      .flatMap((s) =>
        Object.entries(s.byModel).map(
          ([m, t]) => `| ${code(s.key)} | ${code(m)} | ${n(totalOf(t))} |`,
        ),
      );
    const turns = summaries
      .filter((s) => s.turns)
      .flatMap((s) =>
        s.turns!.map(
          (t, i) =>
            `| ${code(s.key)} | ${i + 1} | ${code(t.model)} | ${n(t.tokens.input)} | ${n(t.tokens.cacheRead)} | ${n(t.tokens.output)} | ${n(t.tokens.reasoning)} | ${n(totalOf(t.tokens))} |`,
        ),
      );
    const raw = summaries
      .filter((s) => s.source === "codex" && s.raw.total_tokens > 0)
      .map(
        (s) =>
          `| ${code(s.key)} | ${n(s.raw.input_tokens)} | ${n(s.raw.cached_input_tokens)} | ${n(s.raw.output_tokens)} | ${n(s.raw.reasoning_output_tokens)} | ${n(s.raw.total_tokens)} |`,
      );
    sections.tokens = [
      "Per session:",
      "",
      ...head("Session"),
      ...perSession,
      "",
      "Per source and overall:",
      "",
      ...head("Source"),
      tRow("Claude Code", totals.claudeCode),
      tRow("Codex", totals.codex),
      tRow("**Both**", totals.all),
      "",
      "Per model:",
      "",
      ...head("Model"),
      ...models,
      "",
      "Per session and model (total tokens):",
      "",
      "| Session | Model | Total |",
      "|---|---|---|",
      ...perSessionModel,
      "",
      "Codex per turn, after converting running totals to per-turn figures (turns without usage show 0):",
      "",
      "| Session | Turn | Model | Input | Cache read | Output | of which reasoning | Total |",
      "|---|---|---|---|---|---|---|---|",
      ...turns,
      "",
      "Codex final running totals as recorded (`total_token_usage` of the last `token_count`; `input_tokens` includes cached input):",
      "",
      "| Session | input_tokens | cached_input_tokens | output_tokens | reasoning_output_tokens | total_tokens |",
      "|---|---|---|---|---|---|",
      ...raw,
    ].join("\n");
  }

  // Secrets.
  {
    const rows: [string, string, string][] = [
      [
        "Vendor API key (Anthropic)",
        SECRET.anthropic,
        "tool output (Read of `config/harbor.toml`)",
      ],
      ["Vendor API key (OpenAI)", SECRET.openai, "first prompt"],
      ["Cloud token (AWS access key id)", SECRET.awsKeyId, "first prompt"],
      [
        "Cloud token (AWS secret access key)",
        SECRET.awsSecret,
        "first prompt, as `AWS_SECRET_ACCESS_KEY=`",
      ],
      ["Git token (GitHub)", SECRET.github, "tool output"],
      ["JWT", SECRET.jwt, "tool output"],
      [
        "Private-key block",
        "`-----BEGIN PRIVATE KEY-----` … `-----END PRIVATE KEY-----` (5 lines)",
        "tool output",
      ],
      ["`NAME=value` secret", SECRET.nameValue, "first prompt"],
    ];
    sections.secrets = [
      "| Format (D-87) | Planted value | Where in `cc-secrets` |",
      "|---|---|---|",
      ...rows.map(
        ([f, v, w]) => `| ${f} | ${v.startsWith("`") ? v : code(v)} | ${w} |`,
      ),
      "",
      `Look-alikes that must stay unmasked, in the same session: the commit hash ${code(LOOKALIKE.commit)}, the UUID ${code(LOOKALIKE.uuid)}, and ${LOOKALIKE.env.map(code).join(", ")}.`,
    ].join("\n");
  }

  // Markers.
  {
    const where: Record<keyof typeof MARKER, string> = {
      bothSources:
        "the first prompt and a later reply of `cc-main`, and the first prompt and final answer of the first turn of `cx-cli-main`: the phrase that occurs in both sources",
      toolOutputOnly: "only in a Bash tool output in `cc-main`",
      persistedFileOnly:
        "only in the stored tool-result file of `cc-main` (and its `toolUseResult.stdout`), after the 2 KB preview",
      thinkingOnly: "only in a thinking block of `cc-main`",
      commandOnly: "only in a Bash command (tool input) of `cc-main`",
      subagentOnly:
        "only in Claude Code subagent `cc-main/agent-1` (its final reply) and the parent's copy of that report in the Agent tool result",
      abandonedOnly: "only in the abandoned (rewound) prompt of `cc-rewind`",
      largeLineOnly: "only at the end of the 2 MB tool output in `cc-large`",
      headlessOnly: "only in the Headless `cx-exec` (final reply)",
      archivedOnly: "only in the archived `cx-archived` (prompt)",
      codexSubagentOnly:
        "in the task and report of Codex subagent `cx-subagent`, and the parent's spawn_agent input and agent_message in `cx-cli-main`",
    };
    sections.markers = [
      "| Marker | Where it appears |",
      "|---|---|",
      ...(Object.keys(MARKER) as (keyof typeof MARKER)[]).map(
        (k) => `| ${code(MARKER[k])} | ${where[k]} |`,
      ),
    ].join("\n");
  }

  for (const [name, body] of Object.entries(sections)) {
    const start = `<!-- generated:${name} -->`;
    const end = `<!-- /generated:${name} -->`;
    const a = readme.indexOf(start);
    const b = readme.indexOf(end);
    if (a < 0 || b < 0)
      throw new Error(`README.md is missing the ${start} … ${end} markers`);
    readme =
      readme.slice(0, a + start.length) + "\n" + body + "\n" + readme.slice(b);
  }
  writeFileSync(path, readme);
}

main();
