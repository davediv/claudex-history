import type { Source } from "../bridge/generated/Source";
import type { SubagentSummary } from "../bridge/generated/SubagentSummary";
import { attemptKey, attemptStart, type Chips, type Rows } from "./hooks";
import { MessageView } from "./MessageView";

type EntryProps = {
  rows: Rows;
  /** Its place in the list; its message must have arrived. */
  index: number;
  source: Source;
  /** The session the messages are in: the transcript's, or a subagent's. */
  id: string;
  chips: Chips;
  /** The session's subagents by spawning call, once they have arrived. */
  subagents: ReadonlyMap<string, SubagentSummary> | null;
};

/**
 * The message at `index` of a transcript, with what it needs from those
 * around it: whether it starts its author's run, and where it stands in a
 * rewound attempt.
 */
export function Entry({
  rows,
  index,
  source,
  id,
  chips,
  subagents,
}: EntryProps) {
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
      sessionId={id}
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
