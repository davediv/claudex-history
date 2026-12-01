import { useEffect, useState } from "react";

import { BridgeError, useBackend } from "../bridge";
import type { Source } from "../bridge/generated/Source";
import { IconButton } from "../ui/Button";
import "./export.css";

/** How long "Copied" stays beside the button, in milliseconds. */
const SHOWN_FOR = 2_000;

type CopyMessageProps = {
  source: Source;
  /** The session the message is in: the transcript's, or a subagent's. */
  id: string;
  order: number;
};

/**
 * Copies one message as Markdown (US-30): the core writes it, and it goes
 * on the clipboard. Says it was copied, or why it could not be.
 */
export function CopyMessage({ source, id, order }: CopyMessageProps) {
  const backend = useBackend();
  const [result, setResult] = useState<
    { copied: true } | { copied: false; reason: string } | null
  >(null);

  useEffect(() => {
    if (!result) return;
    const timer = setTimeout(() => setResult(null), SHOWN_FOR);
    return () => clearTimeout(timer);
  }, [result]);

  async function copy() {
    try {
      const markdown = await backend.messageMarkdown(source, id, order);
      await navigator.clipboard.writeText(markdown);
      setResult({ copied: true });
    } catch (reason) {
      setResult({
        copied: false,
        reason: BridgeError.from("messageMarkdown", reason).message,
      });
    }
  }

  return (
    <span className="copy-message">
      <IconButton
        className="copy-message__button"
        label="Copy message as Markdown"
        icon={<CopyIcon />}
        onClick={() => void copy()}
      />
      {result && (
        <span
          className="copy-message__status"
          role="status"
          title={result.copied ? undefined : result.reason}
        >
          {result.copied ? "Copied" : "Not copied"}
        </span>
      )}
    </span>
  );
}

/** Two overlapping pages: copy. */
function CopyIcon() {
  return (
    <svg
      className="icon"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <rect x="5.25" y="5.25" width="8" height="8.5" rx="1.25" />
      <path d="M10.75 5.25V3.5a1.25 1.25 0 0 0-1.25-1.25H3.5A1.25 1.25 0 0 0 2.25 3.5v6.25A1.25 1.25 0 0 0 3.5 11h1.75" />
    </svg>
  );
}
