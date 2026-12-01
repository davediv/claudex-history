// Synthetic sessions of any length, for tests and for trying the interface
// on a long transcript in the mock build (`?generated=5000`, with
// `&outputBytes=20000` for a 30 MB one). Everything is invented (D-98).

import type { Message } from "./generated/Message";
import type { SessionRow } from "./generated/SessionRow";
import { sessionKey } from "./keys";
import type { MockData } from "./mock";

/** A generated session: its list row and its transcript. */
type GeneratedSession = { row: SessionRow; transcript: Message[] };

const START = Date.UTC(2026, 10, 29, 9);
const LINE = "PASS src/search/rank.test.ts > ranks notes by score (3 ms)\n";

/**
 * A Claude Code session of `count` messages, in turns of four: a prompt, a
 * thinking block, a command whose output is `outputBytes` long, and a reply
 * with a code block. Messages are a second apart.
 */
export function generateSession(
  count: number,
  outputBytes = 200,
): GeneratedSession {
  const id = `generated-${count}`;
  const output = LINE.repeat(Math.max(1, Math.ceil(outputBytes / LINE.length)));
  const transcript: Message[] = Array.from({ length: count }, (_, order) => {
    const turn = Math.floor(order / 4);
    const time = new Date(START + order * 1_000).toISOString();
    const base = { order, time, context: null, usage: null, abandoned: false };
    switch (order % 4) {
      case 0:
        return {
          ...base,
          author: "person",
          kind: {
            type: "text",
            text: `Turn ${turn}: run the ranking tests`,
            images: [],
          },
        };
      case 1:
        return {
          ...base,
          author: "agent",
          kind: {
            type: "thinking",
            text: `Turn ${turn}: the tests cover ranking.`,
          },
        };
      case 2:
        return {
          ...base,
          author: "agent",
          kind: {
            type: "toolCall",
            callId: `call-${turn}`,
            name: "command",
            sourceName: "Bash",
            target: "bun test src/search",
            command: "bun test src/search",
            input: { command: "bun test src/search" },
            output: { status: "succeeded", text: output, images: [] },
            edits: [],
          },
        };
      default:
        return {
          ...base,
          author: "agent",
          kind: {
            type: "text",
            text: `Turn ${turn} passed.\n\n\`\`\`ts\nexport const turn = ${turn};\n\`\`\``,
            images: [],
          },
        };
    }
  });
  return {
    row: {
      source: "claudeCode",
      id,
      kind: "mine",
      title: `Generated session of ${count} messages`,
      folder: "/tmp/claudex-fixtures/scratch-notes",
      projectId: null,
      project: null,
      branch: "main",
      lastActive: transcript.at(-1)?.time ?? null,
      subagents: 0,
      state: "sourcePresent",
      resumeBlocked: null,
      starred: false,
      tags: [],
    },
    transcript,
  };
}

/**
 * The fixture corpus with a generated session first in the list, when the
 * page's query asks for one (`?generated=<messages>&outputBytes=<bytes>`).
 */
export function withGenerated(
  data: MockData,
  search: string,
): Pick<MockData, "library" | "transcripts"> {
  const params = new URLSearchParams(search);
  const count = Number(params.get("generated"));
  if (!Number.isInteger(count) || count <= 0) return data;
  const generated = generateSession(
    count,
    Number(params.get("outputBytes")) || undefined,
  );
  return {
    library: [generated.row, ...data.library],
    transcripts: {
      ...data.transcripts,
      [sessionKey(generated.row)]: generated.transcript,
    },
  };
}
