import { memo, useContext, useMemo } from "react";

import type { Marker } from "../bridge/generated/Marker";
import type { Message } from "../bridge/generated/Message";
import type { Source } from "../bridge/generated/Source";
import type { SubagentSummary } from "../bridge/generated/SubagentSummary";
import type { ToolCall } from "../bridge/generated/ToolCall";
import type { TranscriptEntry } from "../bridge/generated/TranscriptEntry";
import { CONTEXT_LABELS } from "../bridge/messages";
import { CopyMessage } from "../export/CopyMessage";
import { formatClock, formatFull } from "../ui/time";
import { IconButton } from "../ui/Button";
import { Chip } from "../ui/Chip";
import { cx } from "../ui/cx";
import { UnfoldIcon } from "../ui/icons";
import { plural } from "../ui/plural";
import { knownSource } from "../ui/sources";
import { Markdown, SessionImages } from "./Markdown";
import { FindContext, HitsContext } from "./find";
import type { ChipBase } from "./hooks";
import { Marked } from "./Marked";
import { SessionContext } from "./session";
import { SubagentTranscript } from "./SubagentTranscript";
import {
  type CutOutput,
  ResultDetail,
  ToolDetail,
  type Whole,
} from "./ToolDetail";
import { type ChipNote, chipNote, noteText, recordLabel } from "./tools";

/**
 * Who a message is from, as its transcript names them. Context is named by
 * its sort, never as the person (D-77).
 */
function authorName(message: Message, source: Source): string {
  if (message.author === "person") return "You";
  if (message.author === "agent") return knownSource(source)?.agent ?? "Agent";
  if (message.kind.type === "unrecognised") return "Unrecognised record";
  return message.context ? CONTEXT_LABELS[message.context] : "Context";
}

/** Where a message stands in an attempt that was rewound (D-55). */
type Rewound = {
  /** Whether it is the attempt's first message, which holds its switch. */
  starts: boolean;
  /** Whether the attempt is open. */
  open: boolean;
  /** Opens or closes the attempt. */
  onToggle: () => void;
};

/** What a message's body needs to show it, its chip and what it opens. */
type MessageBodyProps = {
  entry: TranscriptEntry;
  /** Whether its chip is open. */
  open: boolean;
  /** Opens or closes the chip of the message at `order`. */
  onToggle: (order: number) => void;
  /** The message fetched whole, once "Show all" asked for it. */
  whole: Whole | undefined;
  /** Asks for the message at `order` whole. */
  onShowAll: (order: number) => void;
  /**
   * For a call that spawned a subagent, the subagent, or null when its
   * transcript is not in the library; undefined for any other message, or
   * until the session's subagents have arrived.
   */
  subagent: SubagentSummary | null | undefined;
  /** Where a nested transcript's chips start from. */
  chipBase: ChipBase;
};

type MessageViewProps = MessageBodyProps & {
  /** Whether it starts a run of messages from its author, so it names them. */
  leads: boolean;
  /** For a message of a rewound attempt, where it stands in it. */
  rewound: Rewound | null;
  /**
   * Shows the message at `order` in the conversation around it, where it is
   * listed among the person's prompts alone.
   */
  onShowInConversation?: (order: number) => void;
};

/**
 * One message of a transcript, in the session `SessionContext` names: what
 * was said in full, or a one-line chip for a tool call or thinking that
 * opens in place (D-39), with the time it was recorded and an action that
 * copies it as Markdown (US-30). A prompt listed without the conversation
 * has an action that shows it there.
 */
export const MessageView = memo(function MessageView({
  entry,
  leads,
  rewound,
  onShowInConversation,
  ...chip
}: MessageViewProps) {
  const { source } = useContext(SessionContext);
  const { message } = entry;
  const kind = message.kind;
  const { needle, active } = useContext(FindContext);
  const mine = active?.order === message.order ? active : null;
  const hits = useMemo(
    () => ({
      needle,
      active: mine && { part: mine.part, nth: mine.nth },
    }),
    [needle, mine],
  );
  // A closed rewound attempt shows only its switch.
  if (rewound && !rewound.open && !rewound.starts) return null;
  const author = authorName(message, source);
  const clock = message.time ? formatClock(message.time) : null;
  const marker = kind.type === "marker";
  const named = !marker && (leads || message.author === "context");
  const shown = !rewound || rewound.open;
  return (
    <article
      className={cx(
        "message",
        `message--${message.author}`,
        marker && "message--marker",
        named && "message--leads",
        rewound && "message--abandoned",
      )}
      data-author={message.author}
      aria-label={clock ? `${author}, ${clock}` : author}
    >
      {rewound?.starts && (
        <div className="message__rewound">
          <Chip expanded={rewound.open} onClick={rewound.onToggle}>
            Rewound attempt
          </Chip>
          <span className="message__rewound-note">
            This prompt was rewound and asked again.
          </span>
        </div>
      )}
      {shown && named && <h3 className="message__author">{author}</h3>}
      {shown && (
        <div className="message__body">
          <HitsContext value={hits}>
            <MessageBody entry={entry} {...chip} />
          </HitsContext>
        </div>
      )}
      <div className="message__aside">
        {shown && onShowInConversation && (
          <IconButton
            className="message__jump"
            label="Show in conversation"
            icon={<UnfoldIcon />}
            onClick={() => onShowInConversation(message.order)}
          />
        )}
        {shown && <CopyMessage order={message.order} />}
        {message.time && (
          <time
            className="message__time"
            dateTime={message.time}
            title={formatFull(message.time)}
          >
            {clock}
          </time>
        )}
      </div>
    </article>
  );
});

function MessageBody({
  entry,
  open,
  onToggle,
  whole,
  onShowAll,
  subagent,
  chipBase,
}: MessageBodyProps) {
  const { message, outputChars } = entry;
  const kind = message.kind;
  const toggle = () => onToggle(message.order);
  const output = {
    outputChars,
    whole,
    onShowAll: () => onShowAll(message.order),
  };
  switch (kind.type) {
    case "text":
      // Injected text is shown as recorded, never rendered as the person's.
      if (message.author === "context") {
        return (
          <pre className="context-text">
            <Marked text={kind.text} part="text" />
          </pre>
        );
      }
      return (
        <>
          <Markdown text={kind.text} typed={message.author === "person"} />
          <SessionImages images={kind.images} />
        </>
      );
    case "thinking":
      return (
        <>
          <Chip expanded={open} onClick={toggle}>
            Thinking
          </Chip>
          {open && (
            <div className="thinking">
              <Marked text={kind.text} part="thinking" />
            </div>
          )}
        </>
      );
    case "toolCall": {
      // Only a spawning call has a subagent, or knows it has none.
      if (subagent !== undefined) {
        return (
          <AgentCall
            call={kind}
            subagent={subagent}
            base={chipBase}
            open={open}
            onToggle={toggle}
            output={output}
          />
        );
      }
      const note = chipNote(kind);
      return (
        <>
          <Chip
            expanded={open}
            onClick={toggle}
            label={[kind.sourceName, kind.target, note && noteText(note)]
              .filter(Boolean)
              .join(" ")}
          >
            <span className="chip__tool">{kind.sourceName}</span>
            {kind.target && <span className="chip__target">{kind.target}</span>}
            {note && <ChipNoteView note={note} />}
          </Chip>
          {open && <ToolDetail call={kind} output={kind.output} {...output} />}
        </>
      );
    }
    case "toolResult":
      return (
        <>
          <Chip
            expanded={open}
            onClick={toggle}
            label={`Result of an earlier call, ${kind.callId}`}
          >
            <span className="chip__tool">Result</span>
            <span className="chip__target">{kind.callId}</span>
          </Chip>
          {open && <ResultDetail output={kind.output} {...output} />}
        </>
      );
    case "marker":
      return <MarkerView marker={kind} open={open} onToggle={toggle} />;
    case "unrecognised":
      return (
        <>
          <Chip expanded={open} onClick={toggle}>
            {recordLabel(kind)}
          </Chip>
          {open && (
            <pre className="context-text">
              <Marked text={kind.raw} part="raw" />
            </pre>
          )}
        </>
      );
  }
}

type AgentCallProps = {
  call: ToolCall;
  subagent: SubagentSummary | null;
  base: ChipBase;
  open: boolean;
  onToggle: () => void;
  output: Omit<CutOutput, "output">;
};

/**
 * A call that spawned a subagent: its chip names the subagent and its
 * message count, and opens the call and the subagent's transcript in place
 * (US-11). A subagent whose transcript is missing says so, and the call
 * opens as any other.
 */
function AgentCall({
  call,
  subagent,
  base,
  open,
  onToggle,
  output,
}: AgentCallProps) {
  const { source } = useContext(SessionContext);
  const name = subagent
    ? [subagent.agentType, subagent.description].filter(Boolean).join(": ") ||
      "Subagent"
    : call.target;
  const count = subagent
    ? plural(subagent.messages, "message")
    : "transcript missing";
  return (
    <>
      <Chip
        expanded={open}
        onClick={onToggle}
        label={[call.sourceName, name, count].filter(Boolean).join(" · ")}
      >
        <span className="chip__tool">{call.sourceName}</span>
        {name && <span className="chip__target">{name}</span>}
        <span className="chip__note">{count}</span>
      </Chip>
      {open &&
        (subagent ? (
          // The call itself, its task and report, then what the subagent did.
          <>
            <ToolDetail call={call} output={call.output} {...output} />
            <SubagentTranscript source={source} id={subagent.id} base={base} />
          </>
        ) : (
          <>
            <p className="tool-detail__note">
              This subagent’s transcript is not in the library.
            </p>
            <ToolDetail call={call} output={call.output} {...output} />
          </>
        ))}
    </>
  );
}

/**
 * A boundary in the session: a compaction, labelled, with its summary
 * closed until opened (D-77), or a turn that was stopped.
 */
function MarkerView({
  marker,
  open,
  onToggle,
}: {
  marker: Marker;
  open: boolean;
  onToggle: () => void;
}) {
  if (marker.kind !== "compaction") {
    return (
      <p className="marker">
        <span className="marker__label">Turn stopped</span>
        {marker.text && (
          <span className="marker__note">
            <Marked text={marker.text} part="text" />
          </span>
        )}
      </p>
    );
  }
  return (
    <div className="marker">
      <Chip expanded={open} onClick={marker.text ? onToggle : undefined}>
        Conversation compacted
      </Chip>
      {open && marker.text && (
        <div className="marker__summary">
          <Markdown text={marker.text} part="summary" />
        </div>
      )}
    </div>
  );
}

/** A chip's trailing note: lines added and removed, or passed or failed. */
function ChipNoteView({ note }: { note: ChipNote }) {
  if (note.type === "diff") {
    return (
      <span className="chip__note">
        <span className="chip__added">+{note.added}</span>{" "}
        <span className="chip__removed">−{note.removed}</span>
      </span>
    );
  }
  return (
    <span className={`chip__note chip__status chip__status--${note.status}`}>
      {note.status}
    </span>
  );
}
