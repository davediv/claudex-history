import { memo } from "react";

import type { Author } from "../bridge/generated/Author";
import type { Message } from "../bridge/generated/Message";
import type { Source } from "../bridge/generated/Source";
import type { TranscriptEntry } from "../bridge/generated/TranscriptEntry";
import { formatClock, formatFull } from "../library/time";
import { Chip } from "../ui/Chip";
import { cx } from "../ui/cx";
import { Markdown, SessionImage } from "./Markdown";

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
};

/**
 * One message of a transcript: what was said in full, or a one-line chip for
 * a tool call or thinking (D-39), with the time it was recorded.
 */
export const MessageView = memo(function MessageView({
  entry,
  source,
  leads,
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
        <MessageBody message={message} />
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

function MessageBody({ message }: { message: Message }) {
  const kind = message.kind;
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
      return <Chip>Thinking</Chip>;
    case "toolCall":
      return (
        <Chip label={[kind.sourceName, kind.target].filter(Boolean).join(" ")}>
          <span className="chip__tool">{kind.sourceName}</span>
          {kind.target && <span className="chip__target">{kind.target}</span>}
        </Chip>
      );
    case "toolResult":
      return (
        <Chip label={`Result of an earlier call, ${kind.callId}`}>
          <span className="chip__tool">Result</span>
          <span className="chip__target">{kind.callId}</span>
        </Chip>
      );
    case "marker":
      return <Chip>{kind.kind}</Chip>;
    case "unrecognised":
      return <Chip>Unrecognised record</Chip>;
  }
}
