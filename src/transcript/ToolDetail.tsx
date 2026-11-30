import type { ReactNode } from "react";

import type { Message } from "../bridge/generated/Message";
import type { ToolCall } from "../bridge/generated/ToolCall";
import type { ToolOutput } from "../bridge/generated/ToolOutput";
import { Button } from "../ui/Button";
import { Diff } from "./Diff";
import { LongText } from "./LongText";
import { Marked } from "./Marked";
import { SessionImage } from "./Markdown";
import { commandOf, inputText } from "./tools";

/** A message fetched whole for "Show all", as far as it has got. */
export type Whole =
  | { status: "loading" }
  | { status: "ready"; message: Message }
  | { status: "failed"; error: string };

type CutOutput = {
  /** The output as the page carried it, perhaps cut. */
  output: ToolOutput | null;
  /** Its full length in characters, when it was cut. */
  outputChars: number | null;
  /** The whole message, once asked for. */
  whole: Whole | undefined;
  /** Asks for the whole message. */
  onShowAll: () => void;
};

/**
 * What a tool call did, opened in place (US-10): the command it ran or the
 * diff of the files it changed, else its input; then its output.
 */
export function ToolDetail({
  call,
  ...output
}: { call: ToolCall } & CutOutput) {
  const command = call.name === "command" ? commandOf(call) : null;
  return (
    <div className="tool-detail">
      {command !== null ? (
        <Section title="Command">
          <pre className="tool-detail__code">
            $ <Marked text={command} part="command" />
          </pre>
        </Section>
      ) : call.edits.length > 0 ? (
        <Diff edits={call.edits} />
      ) : (
        <Section title="Input">
          <pre className="tool-detail__code">
            <Marked text={inputText(call.input)} part="input" />
          </pre>
        </Section>
      )}
      <Output {...output} />
    </div>
  );
}

/** A tool result whose call this session does not hold. */
export function ResultDetail(output: CutOutput) {
  return (
    <div className="tool-detail">
      <Output {...output} />
    </div>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="tool-detail__section">
      <h4 className="tool-detail__heading">{title}</h4>
      {children}
    </section>
  );
}

/** A tool's output: cut at the size cap with "Show all" (D-79). */
function Output({ output, outputChars, whole, onShowAll }: CutOutput) {
  const full = whole?.status === "ready" ? outputOf(whole.message) : null;
  const shown = full ?? output;
  if (!shown) {
    return <p className="tool-detail__note">No output was recorded.</p>;
  }
  const failed = shown.status === "failed";
  const cut = outputChars !== null && !full;
  return (
    <Section title={failed ? "Output · failed" : "Output"}>
      {shown.text ? (
        <LongText text={shown.text} part="output" />
      ) : (
        <p className="tool-detail__note">The output is empty.</p>
      )}
      {shown.images.length > 0 && (
        <div className="message__images">
          {shown.images.map((image, at) => (
            <SessionImage key={at} image={image} />
          ))}
        </div>
      )}
      {cut && (
        <div className="tool-detail__cut">
          <span>
            Showing the first {shown.text.length.toLocaleString("en-US")} of{" "}
            {outputChars.toLocaleString("en-US")} characters.
          </span>
          <Button onClick={onShowAll} disabled={whole?.status === "loading"}>
            {whole?.status === "loading" ? "Loading…" : "Show all"}
          </Button>
          {whole?.status === "failed" && (
            <span role="alert">{whole.error}</span>
          )}
        </div>
      )}
    </Section>
  );
}

/** The output a whole message carries, if it is a tool's. */
function outputOf(message: Message): ToolOutput | null {
  const kind = message.kind;
  if (kind.type === "toolCall") return kind.output;
  if (kind.type === "toolResult") return kind.output;
  return null;
}
