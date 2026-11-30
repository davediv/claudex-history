import { memo } from "react";

import type { Author } from "../bridge/generated/Author";
import type { Source } from "../bridge/generated/Source";
import type { TranscriptEntry } from "../bridge/generated/TranscriptEntry";
import { formatClock, formatFull } from "../library/time";
import { Chip } from "../ui/Chip";
import { cx } from "../ui/cx";
import { Markdown, SessionImage } from "./Markdown";
import { ResultDetail, ToolDetail, type Whole } from "./ToolDetail";
import { type ChipNote, chipNote, noteText } from "./tools";

/** What the agent of each known source is called in a transcript. */
const AGENTS: Record<string, string> = { claudeCode: "Claude", codex: "Codex" };

/** Who a message is from, as its transcript names them. */
function authorName(author: Author, source: Source): string {
  if (author === "person") return "You";
  if (author === "agent") return AGENTS[source] ?? "Agent";
  return "Context";
}

type MessageViewProps = {
  entry: TranscriptEntry;
  /** The session's source, which names its agent. */
  source: Source;
  /** Whether it starts a run of messages from its author, so it names them. */
  leads: boolean;
  /** Whether its chip is open. */
  open: boolean;
  /** Opens or closes the chip of the message at `order`. */
  onToggle: (order: number) => void;
  /** The message fetched whole, once "Show all" asked for it. */
  whole: Whole | undefined;
  /** Asks for the message at `order` whole. */
  onShowAll: (order: number) => void;
};

/**
 * One message of a transcript: what was said in full, or a one-line chip for
 * a tool call or thinking that opens in place (D-39), with the time it was
 * recorded.
 */
export const MessageView = memo(function MessageView({
  entry,
  source,
  leads,
  ...chip
}: MessageViewProps) {
  const { message } = entry;
  const author = authorName(message.author, source);
  const clock = message.time ? formatClock(message.time) : null;
  return (
    <article
      className={cx(
        "message",
        `message--${message.author}`,
        leads && "message--leads",
      )}
      aria-label={clock ? `${author}, ${clock}` : author}
    >
      {leads && <h3 className="message__author">{author}</h3>}
      <div className="message__body">
        <MessageBody entry={entry} {...chip} />
      </div>
      {message.time && (
        <time
          className="message__time"
          dateTime={message.time}
          title={formatFull(message.time)}
        >
          {clock}
        </time>
      )}
    </article>
  );
});

type MessageBodyProps = Omit<MessageViewProps, "source" | "leads">;

function MessageBody({
  entry,
  open,
  onToggle,
  whole,
  onShowAll,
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
      return (
        <>
          <Markdown text={kind.text} typed={message.author === "person"} />
          {kind.images.length > 0 && (
            <div className="message__images">
              {kind.images.map((image, at) => (
                <SessionImage key={at} image={image} />
              ))}
            </div>
          )}
        </>
      );
    case "thinking":
      return (
        <>
          <Chip expanded={open} onClick={toggle}>
            Thinking
          </Chip>
          {open && <div className="thinking">{kind.text}</div>}
        </>
      );
    case "toolCall": {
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
      return <Chip>{kind.kind}</Chip>;
    case "unrecognised":
      return <Chip>Unrecognised record</Chip>;
  }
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
