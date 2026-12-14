import type { SubagentSummary } from "../bridge/generated/SubagentSummary";
import { attemptKey, attemptStart, type Chips, type Rows } from "./hooks";
import { MessageView } from "./MessageView";

type EntryProps = {
  rows: Rows;
  /** Its place in the list; its message must have arrived. */
  index: number;
  chips: Chips;
  /** The session's subagents by spawning call, once they have arrived. */
  subagents: ReadonlyMap<string, SubagentSummary> | null;
  /**
   * Shows the message at `order` in the conversation, where the list holds
   * the person's prompts alone.
   */
  onShowInConversation?: (order: number) => void;
};

/**
 * The message at `index` of a transcript, with what it needs from those
 * around it: whether it starts its author's run, and where it stands in a
 * rewound attempt.
 */
export function Entry({
  rows,
  index,
  chips,
  subagents,
  onShowInConversation,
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
      // Among the prompts alone, each is a turn of its own.
      leads={
        onShowInConversation !== undefined ||
        before?.message.author !== message.author
      }
      onShowInConversation={onShowInConversation}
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
