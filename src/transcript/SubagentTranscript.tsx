import { useContext, useEffect, useMemo, useRef, useState } from "react";

import { useBackend } from "../bridge";
import type { Source } from "../bridge/generated/Source";
import { usePager } from "../bridge/pager";
import { Button } from "../ui/Button";
import { plural } from "../ui/plural";
import { Entry } from "./Entry";
import { BEHIND_CHIP, FindContext } from "./find";
import {
  type ChipBase,
  fetchTranscript,
  useChips,
  useSubagents,
} from "./hooks";
import {
  type Landed,
  landingAt,
  markOf,
  TargetContext,
  useScrollToMatch,
} from "./target";
import { SessionContext } from "./session";

/** The messages a nested transcript fetches, and shows, at a time. */
const NESTED_PAGE = 100;

/**
 * A subagent's transcript, opened in place inside its parent's (US-11,
 * D-80): the same messages and chips, a subagent of its own opening a level
 * deeper. Long ones show their first messages, and more on request.
 */
export function SubagentTranscript({
  source,
  id,
  base,
}: {
  source: Source;
  id: string;
  /** The parent's chips, which these follow on Expand all and Collapse all. */
  base: ChipBase;
}) {
  const query = useMemo(
    () => ({ source, id, view: "conversation" as const }),
    [source, id],
  );
  const session = useMemo(() => ({ source, id }), [source, id]);
  const pager = usePager(fetchTranscript, NESTED_PAGE, query, null);
  const chips = useChips(source, id, base);
  const subagents = useSubagents(source, id);
  const [limit, setLimit] = useState(NESTED_PAGE);
  const total = pager.total ?? 0;

  // A search hit inside this subagent lands on its message (D-80).
  const backend = useBackend();
  const target = useContext(TargetContext);
  const [landed, setLanded] = useState<Landed | null>(null);
  const reveal = chips.reveal;
  useEffect(() => {
    if (!target || target.sessionId !== id) return;
    let live = true;
    backend.transcriptPosition(source, id, "conversation", target.order).then(
      (index) => {
        if (!live) return;
        setLimit((count) => Math.max(count, index + 1));
        if (BEHIND_CHIP.has(target.part)) reveal(target.order);
        setLanded(landingAt(target, index));
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [backend, source, id, target, reveal]);
  const mark = markOf(target, landed);
  const section = useRef<HTMLElement>(null);
  useScrollToMatch(section, mark.active);
  const shown = Math.min(total, limit);
  useEffect(() => pager.show(0, Math.max(0, shown - 1)), [pager, shown]);

  const entries = [];
  for (let index = 0; index < shown && pager.rowAt(index); index += 1) {
    entries.push(
      <Entry
        key={index}
        rows={pager}
        index={index}
        chips={chips}
        subagents={subagents}
      />,
    );
  }

  return (
    // Find steps through its parent's messages only; a search hit in this
    // subagent is marked here. Its messages are the subagent's own.
    <FindContext value={mark}>
      <SessionContext value={session}>
        <section
          ref={section}
          className="subagent"
          aria-label="Subagent transcript"
        >
          {pager.total === null && !pager.error && (
            <p className="tool-detail__note">
              Loading the subagent’s transcript…
            </p>
          )}
          {pager.total === null && pager.error && (
            <p className="tool-detail__note" role="alert">
              The subagent’s transcript could not be loaded:{" "}
              {pager.error.message}
            </p>
          )}
          {entries}
          {total > shown && (
            <Button onClick={() => setLimit((count) => count + NESTED_PAGE)}>
              Show{" "}
              {plural(Math.min(NESTED_PAGE, total - shown), "more message")}
            </Button>
          )}
        </section>
      </SessionContext>
    </FindContext>
  );
}
