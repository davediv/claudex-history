import { useEffect, useMemo, useState } from "react";

import type { Source } from "../bridge/generated/Source";
import { usePager } from "../bridge/pager";
import { Button } from "../ui/Button";
import { Entry } from "./Entry";
import { FindContext, type FindState } from "./find";
import {
  type ChipBase,
  fetchTranscript,
  useChips,
  useSubagents,
} from "./hooks";

/** The messages a nested transcript fetches, and shows, at a time. */
const NESTED_PAGE = 100;

const NO_FIND: FindState = { needle: "", active: null };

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
  const query = useMemo(() => ({ source, id, context: false }), [source, id]);
  const pager = usePager(fetchTranscript, NESTED_PAGE, query, null);
  const chips = useChips(source, id, base);
  const subagents = useSubagents(source, id);
  const [limit, setLimit] = useState(NESTED_PAGE);
  const total = pager.total ?? 0;
  const shown = Math.min(total, limit);
  useEffect(() => pager.show(0, Math.max(0, shown - 1)), [pager, shown]);

  const entries = [];
  for (let index = 0; index < shown && pager.rowAt(index); index += 1) {
    entries.push(
      <Entry
        key={index}
        rows={pager}
        index={index}
        source={source}
        chips={chips}
        subagents={subagents}
      />,
    );
  }

  return (
    // Find steps through its parent's messages only.
    <FindContext value={NO_FIND}>
      <section className="subagent" aria-label="Subagent transcript">
        {pager.total === null && !pager.error && (
          <p className="tool-detail__note">
            Loading the subagent’s transcript…
          </p>
        )}
        {pager.total === null && pager.error && (
          <p className="tool-detail__note" role="alert">
            The subagent’s transcript could not be loaded: {pager.error.message}
          </p>
        )}
        {entries}
        {total > shown && (
          <Button onClick={() => setLimit((count) => count + NESTED_PAGE)}>
            Show {Math.min(NESTED_PAGE, total - shown)} more messages
          </Button>
        )}
      </section>
    </FindContext>
  );
}
