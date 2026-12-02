import { useContext } from "react";

import { BridgeError, useBackend } from "../bridge";
import { SessionContext } from "../transcript/session";
import { IconButton } from "../ui/Button";
import { copyText } from "../ui/clipboard";
import { CopyIcon } from "../ui/icons";
import { useTransient } from "../ui/useTransient";
import "./export.css";

/** How long "Copied" stays beside the button, in milliseconds. */
const SHOWN_FOR = 2_000;

/** What the last copy did. */
type Copied = { copied: true } | { copied: false; reason: string };

/**
 * Copies one message, at `order` in the session around, as Markdown
 * (US-30): the core writes it, and it goes on the clipboard. Says it was
 * copied, or why it could not be.
 */
export function CopyMessage({ order }: { order: number }) {
  const backend = useBackend();
  const { source, id } = useContext(SessionContext);
  const [result, show] = useTransient<Copied>(SHOWN_FOR);

  async function copy() {
    try {
      const markdown = await backend.messageMarkdown(source, id, order);
      await copyText(markdown);
      show({ copied: true });
    } catch (reason) {
      show({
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
