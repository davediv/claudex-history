import type { Source } from "../bridge/generated/Source";
import type { SubagentSummary } from "../bridge/generated/SubagentSummary";
import type { TranscriptEntry } from "../bridge/generated/TranscriptEntry";
import type { Chips } from "./hooks";
import { MessageView } from "./MessageView";

/** Where a list's messages come from: those that have arrived, by index. */
export type Rows = { rowAt(index: number): TranscriptEntry | undefined };

type EntryProps = {
  rows: Rows;
  /** Its place in the list; its message must have arrived. */
  index: number;
  source: Source;
  chips: Chips;
  /** The session's subagents by spawning call, once they have arrived. */
  subagents: ReadonlyMap<string, SubagentSummary> | null;
};

/**
 * The message at `index` of a transcript, with what it needs from those
 * around it: whether it starts its author's run, and where it stands in a
 * rewound attempt.
 */
export function Entry({ rows, index, source, chips, subagents }: EntryProps) {
  const entry = rows.rowAt(index)!;
  const { message } = entry;
  const before = rows.rowAt(index - 1);
  const attempt = message.abandoned ? attemptStart(rows, index) : null;
  const kind = message.kind;
  const spawns = kind.type === "toolCall" && kind.name === "agent";
  return (
    <MessageView
      entry={entry}
      source={source}
      leads={before?.message.author !== message.author}
      open={chips.isOpen(message.order)}
      onToggle={chips.toggle}
      whole={chips.whole.get(message.order)}
      onShowAll={chips.showAll}
      rewound={
        attempt === null
          ? null
          : {
              starts: attempt === message.order,
              open: chips.isOpen(attemptKey(attempt)),
              onToggle: () => chips.toggle(attemptKey(attempt)),
            }
      }
      chipBase={chips.base}
      subagent={
        spawns && subagents ? (subagents.get(kind.callId) ?? null) : undefined
      }
    />
  );
}

/**
 * The order of the first message of the rewound attempt the message at
 * `index` belongs to, as far back as its messages have arrived (D-55).
 */
function attemptStart(rows: Rows, index: number): number {
  let start = index;
  while (rows.rowAt(start - 1)?.message.abandoned) start -= 1;
  return rows.rowAt(start)!.message.order;
}

/**
 * The key a rewound attempt's open state goes by: apart from its first
 * message's own chip, which goes by that message's order.
 */
function attemptKey(order: number): number {
  return -1 - order;
}
