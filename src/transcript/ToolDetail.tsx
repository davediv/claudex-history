import type { ReactNode } from "react";

import type { CommandState } from "../bridge";
import type { Message } from "../bridge/generated/Message";
import type { ToolCall } from "../bridge/generated/ToolCall";
import type { ToolOutput } from "../bridge/generated/ToolOutput";
import { Button } from "../ui/Button";
import { Diff } from "./Diff";
import { LongText } from "./LongText";
import { Marked } from "./Marked";
import { SessionImages } from "./Markdown";
import { callInput, outputOf } from "../bridge/messages";

/** A message fetched whole for "Show all", as far as it has got. */
export type Whole = CommandState<Message>;

/** A tool's output as a page carried it, and how to have it whole. */
export type CutOutput = {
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
  const input = callInput(call);
  return (
    <div className="tool-detail">
      {input.part === "diff" ? (
        <Diff edits={input.edits} />
      ) : (
        <Section title={input.part === "command" ? "Command" : "Input"}>
          <pre className="tool-detail__code">
            {input.part === "command" && "$ "}
            <Marked text={input.text} part={input.part} />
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
  const full = whole?.status === "ready" ? outputOf(whole.data) : null;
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
      <SessionImages images={shown.images} />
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
            <span role="alert">{whole.error.message}</span>
          )}
        </div>
      )}
    </Section>
  );
}
