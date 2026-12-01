// The Markdown the core writes for a copied message and an exported session
// (src-tauri/src/export), as the mock backend serves it from its
// transcripts: the same layout, so the interface can be tried in a browser.

import type { ContextKind } from "./generated/ContextKind";
import type { ExportOptions } from "./generated/ExportOptions";
import type { FileEdit } from "./generated/FileEdit";
import type { Image } from "./generated/Image";
import type { Marker } from "./generated/Marker";
import type { Message } from "./generated/Message";
import type { SubagentSummary } from "./generated/SubagentSummary";
import type { ToolCall } from "./generated/ToolCall";
import type { ToolOutput } from "./generated/ToolOutput";
import { mockMask } from "./mock-mask";

/** What an export reads of a session and the subagents it started. */
export type ExportedSession = {
  id: string;
  title: string | null;
  /** What its source is called, such as "Claude Code". */
  sourceName: string;
  /** What its agent is called in a transcript, such as "Claude". */
  agent: string;
  project: string | null;
  branch: string | null;
  started: string | null;
  lastActive: string | null;
  models: string[];
  /** Every message of the session `id`, in recorded order. */
  messages(id: string): Message[];
  /** The subagents the session `id` started. */
  subagents(id: string): SubagentSummary[];
};

const CONTEXT: Record<ContextKind, string> = {
  systemReminder: "System reminder",
  hookOutput: "Hook output",
  commandWrapper: "Command",
  environment: "Environment",
  developer: "Developer message",
  other: "Context",
};

/** The session as Markdown, as `options` asks, and its proposed file name. */
export function mockSessionMarkdown(
  session: ExportedSession,
  options: ExportOptions,
): { markdown: string; fileName: string } {
  const facts: [string, string | null][] = [
    ["Source", session.sourceName],
    ["Project", session.project],
    ["Branch", session.branch],
    ["Started", session.started && when(session.started)],
    ["Last active", session.lastActive && when(session.lastActive)],
    [
      session.models.length > 1 ? "Models" : "Model",
      session.models.join(", ") || null,
    ],
  ];
  let markdown = `# ${session.title ?? "Untitled session"}\n`;
  for (const [label, value] of facts) {
    if (value) markdown += `\n- **${label}:** ${value}`;
  }
  const body = transcript(session, options, session.id, 0, [session.id]);
  if (body) markdown += `\n\n${body}`;
  const day = session.started ?? session.lastActive;
  return {
    markdown: outgoing(`${markdown}\n`, options.mask),
    fileName: fileName(session.title, day ? when(day).slice(0, 10) : null),
  };
}

/** One message as Markdown, alone, its likely secrets masked. */
export function mockMessageMarkdown(message: Message): string {
  return outgoing(block(message) ?? "", true);
}

/** What leaves the app, masked unless `mask` is off, as the core's own. */
function outgoing(markdown: string, mask: boolean): string {
  return mask ? mockMask(markdown) : markdown;
}

/** `time` (RFC 3339) in the local zone, such as `2026-11-24 14:00 (UTC+02:00)`. */
function when(time: string): string {
  const date = new Date(time);
  const two = (value: number) => String(value).padStart(2, "0");
  const east = -date.getTimezoneOffset();
  const sign = east < 0 ? "-" : "+";
  const offset = `${sign}${two(Math.floor(Math.abs(east) / 60))}:${two(Math.abs(east) % 60)}`;
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())} ${two(date.getHours())}:${two(date.getMinutes())} (UTC${offset})`;
}

function fileName(title: string | null, day: string | null): string {
  const kept = (title ?? "")
    .replace(/[\p{Cc}/\\:*?"<>|]/gu, " ")
    .split(/\s+/)
    .filter(Boolean)
    .join(" ")
    .replace(/^[. ]+/, "");
  const name = Array.from(kept).slice(0, 80).join("").trimEnd();
  return `${name || "Untitled session"}${day ? ` ${day}` : ""}.md`;
}

function includes(message: Message, options: ExportOptions): boolean {
  const kind = message.kind;
  if (kind.type === "marker") {
    return kind.kind !== "turnStarted" && kind.kind !== "turnCompleted";
  }
  if (message.author === "context") return false;
  if (kind.type === "thinking") return options.thinking;
  if (kind.type === "toolCall" || kind.type === "toolResult") {
    return options.toolCalls;
  }
  return kind.type === "text";
}

function transcript(
  session: ExportedSession,
  options: ExportOptions,
  id: string,
  depth: number,
  path: string[],
): string {
  const messages = session
    .messages(id)
    .filter((message) => includes(message, options));
  const subagents = new Map(
    options.toolCalls
      ? session
          .subagents(id)
          .flatMap((child) =>
            child.callId ? [[child.callId, child] as const] : [],
          )
      : [],
  );
  const parts: string[] = [];
  for (let start = 0; start < messages.length;) {
    const abandoned = messages[start].abandoned;
    let end = start;
    while (end < messages.length && messages[end].abandoned === abandoned) {
      end += 1;
    }
    const written = run(
      session,
      options,
      messages.slice(start, end),
      subagents,
      depth + (abandoned ? 1 : 0),
      path,
    );
    if (written) {
      parts.push(
        abandoned
          ? quoted(
              `**Rewound attempt:** this prompt was rewound and asked again.\n\n${written}`,
            )
          : written,
      );
    }
    start = end;
  }
  return parts.join("\n\n");
}

function run(
  session: ExportedSession,
  options: ExportOptions,
  messages: Message[],
  subagents: ReadonlyMap<string, SubagentSummary>,
  depth: number,
  path: string[],
): string {
  const blocks: string[] = [];
  let speaking: Message["author"] | null = null;
  for (const message of messages) {
    let written = block(message);
    if (written === null) continue;
    const kind = message.kind;
    if (kind.type === "marker") {
      blocks.push(written);
      speaking = null;
      continue;
    }
    if (kind.type === "toolCall" && kind.name === "agent") {
      const child = subagents.get(kind.callId);
      written += child
        ? `\n\n${subagent(session, options, child, depth + 1, path)}`
        : "\n\n*This subagent’s transcript is not in the library.*";
    }
    if (speaking !== message.author) {
      const name = message.author === "person" ? "You" : session.agent;
      blocks.push(`${"#".repeat(Math.min(2 + depth, 6))} ${name}`);
      speaking = message.author;
    }
    blocks.push(written);
  }
  return blocks.join("\n\n");
}

function subagent(
  session: ExportedSession,
  options: ExportOptions,
  child: SubagentSummary,
  depth: number,
  path: string[],
): string {
  const name =
    [child.agentType, child.description].filter(Boolean).join(": ") ||
    "Subagent";
  let written = `**Subagent transcript:** ${name}`;
  if (!path.includes(child.id)) {
    const body = transcript(session, options, child.id, depth, [
      ...path,
      child.id,
    ]);
    if (body) written += `\n\n${body}`;
  }
  return quoted(written);
}

function block(message: Message): string | null {
  const kind = message.kind;
  let written: string;
  switch (kind.type) {
    case "text":
      if (message.author === "context") {
        written = [
          `**${message.context ? CONTEXT[message.context] : "Context"}**`,
          fenced("", kind.text),
          ...kind.images.map(image),
        ].join("\n\n");
      } else {
        written = [kind.text.trimEnd(), ...kind.images.map(image)]
          .filter(Boolean)
          .join("\n\n");
      }
      break;
    case "thinking":
      written = kind.text.trim()
        ? quoted(`**Thinking**\n\n${kind.text.trimEnd()}`)
        : "";
      break;
    case "toolCall":
      written = toolCall(kind);
      break;
    case "toolResult":
      written = [
        `**Result of an earlier call** ${code(kind.callId)}`,
        ...output(kind.output),
      ].join("\n\n");
      break;
    case "marker":
      written = marker(kind);
      break;
    case "unrecognised": {
      const label =
        kind.reason === "malformed"
          ? "Malformed line"
          : kind.recordType
            ? `Unknown record · ${kind.recordType}`
            : "Unknown record";
      written = `**${label}**\n\n${fenced("", kind.raw)}`;
      break;
    }
  }
  return written ? written : null;
}

function toolCall(call: ToolCall): string {
  const parts = [
    call.command === null && call.target
      ? `**Tool call: ${call.sourceName}** ${code(call.target)}`
      : `**Tool call: ${call.sourceName}**`,
  ];
  if (call.command !== null) {
    parts.push("Command:", fenced("sh", call.command));
  } else if (call.edits.length > 0) {
    for (const edit of call.edits) {
      parts.push(`${editLabel(edit)}:`);
      const lines = diff(edit);
      if (lines) parts.push(fenced("diff", lines));
    }
  } else {
    parts.push(
      "Input:",
      typeof call.input === "string"
        ? fenced("", call.input)
        : fenced("json", JSON.stringify(sorted(call.input), null, 2)),
    );
  }
  parts.push(...output(call.output));
  return parts.join("\n\n");
}

/** `value` with its object keys in order, as the core writes JSON. */
function sorted(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sorted);
  if (value && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value)
        .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
        .map(([key, entry]) => [key, sorted(entry)]),
    );
  }
  return value;
}

function output(output: ToolOutput | null): string[] {
  if (!output) return ["Output: *none recorded*"];
  const label = output.status === "failed" ? "Output (failed):" : "Output:";
  if (!output.text && output.images.length === 0) return [`${label} *empty*`];
  return [
    label,
    ...(output.text ? [fenced("", output.text)] : []),
    ...output.images.map(image),
  ];
}

function editLabel({ path, change }: FileEdit): string {
  switch (change.type) {
    case "modified":
      return code(path);
    case "created":
      return `${code(path)} (created)`;
    case "deleted":
      return `${code(path)} (deleted)`;
    case "moved":
      return `${code(path)} → ${code(change.to)}`;
  }
}

function diff(edit: FileEdit): string {
  const lines: string[] = [];
  for (const hunk of edit.hunks) {
    if (hunk.oldStart === null || hunk.newStart === null) {
      lines.push("@@");
    } else {
      const before = hunk.lines.filter((line) => line.op !== "added").length;
      const after = hunk.lines.filter((line) => line.op !== "removed").length;
      lines.push(
        `@@ -${hunk.oldStart},${before} +${hunk.newStart},${after} @@`,
      );
    }
    for (const line of hunk.lines) {
      const mark =
        line.op === "added" ? "+" : line.op === "removed" ? "-" : " ";
      lines.push(`${mark}${line.text}`);
    }
  }
  return lines.join("\n");
}

function marker(marker: Marker): string {
  const text = marker.text?.trimEnd() ?? "";
  switch (marker.kind) {
    case "compaction":
      return text
        ? quoted(`**Conversation compacted**\n\n${text}`)
        : "*Conversation compacted.*";
    case "turnAborted":
      return text ? `*Turn stopped:* ${text}` : "*Turn stopped.*";
    case "turnStarted":
      return "*Turn started.*";
    case "turnCompleted":
      return "*Turn completed.*";
  }
}

function image(image: Image): string {
  return image.type === "inline"
    ? `*[Image: ${image.mediaType}, not included]*`
    : `![Image](<${image.url}>)`;
}

function longestRun(text: string): number {
  return Math.max(0, ...(text.match(/`+/g) ?? []).map((run) => run.length));
}

function fenced(info: string, text: string): string {
  const fence = "`".repeat(Math.max(longestRun(text), 2) + 1);
  return `${fence}${info}\n${text.replace(/[\r\n]+$/, "")}\n${fence}`;
}

function code(text: string): string {
  const ticks = "`".repeat(longestRun(text) + 1);
  const pad = text.startsWith("`") || text.endsWith("`") ? " " : "";
  return `${ticks}${pad}${text}${pad}${ticks}`;
}

function quoted(markdown: string): string {
  return markdown
    .split(/\r?\n/)
    .map((line) => (line ? `> ${line}` : ">"))
    .join("\n");
}
