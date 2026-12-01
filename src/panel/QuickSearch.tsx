import {
  type KeyboardEvent,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { BridgeError, useBackend } from "../bridge";
import type { SearchGroup } from "../bridge/generated/SearchGroup";
import type { SearchHit } from "../bridge/generated/SearchHit";
import {
  type FilterChip,
  searchText,
  toFilters,
  chipText,
} from "../search/operators";
import { resumeBlocked } from "../resume/resume";
import { SearchBar } from "../search/SearchBar";
import { resultsOf } from "../search/hits";
import { kindLabel } from "../search/kinds";
import { useSearch } from "../search/useSearch";
import { SettingsProvider } from "../settings/SettingsProvider";
import { useIndexRunning } from "../shell/useIndexStatus";
import { EmptyState, NoticeBanner } from "../ui/Feedback";
import { SourceBadge } from "../ui/SourceBadge";
import { formatAgo } from "../ui/time";
import { messageText } from "./copy";
import "./panel.css";

/** A session the panel lists, by its best hit. */
type Row = { group: SearchGroup; hit: SearchHit };

/** The id of the row at `index`, for the field's active descendant. */
function rowId(index: number): string {
  return `panel-hit-${index}`;
}

/**
 * The quick-search panel (US-18, US-19, D-58): a search field with the main
 * window's operators and chips, and the sessions it finds, each by its best
 * hit. Enter opens the main window on that hit's message, Cmd+Enter resumes
 * its session in the terminal, Cmd+C copies the message, Esc puts the panel
 * away.
 */
export function QuickSearch() {
  return (
    <SettingsProvider>
      <Panel />
    </SettingsProvider>
  );
}

function Panel() {
  const backend = useBackend();
  const field = useRef<HTMLInputElement>(null);
  const [text, setText] = useState("");
  const [chips, setChips] = useState<FilterChip[]>([]);
  const filters = useMemo(() => toFilters(chips), [chips]);
  // The same search as the main window's, in the sessions it lists first.
  const query = searchText(text);
  const search = useSearch(query, "mine", "relevance", filters, false);
  const building = useIndexRunning();
  const results = resultsOf(search);
  const rows: Row[] = (results?.groups ?? []).flatMap((group) =>
    group.hits[0] ? [{ group, hit: group.hits[0] }] : [],
  );
  // The arrows' place, back at the top for each new answer.
  const [cursor, setCursor] = useState({ for: results, at: 0 });
  const active =
    cursor.for === results ? Math.min(cursor.at, rows.length - 1) : 0;
  const [copied, setCopied] = useState<string | null>(null);

  // Shown, the field takes the keys with its text selected, and the core
  // hears the panel is on screen (NFR-04).
  useEffect(() => {
    function onShown() {
      field.current?.focus();
      field.current?.select();
      requestAnimationFrame(() => {
        backend.panelShown().catch(() => undefined);
      });
    }
    window.addEventListener("focus", onShown);
    return () => window.removeEventListener("focus", onShown);
  }, [backend]);

  function open(row: Row | undefined) {
    if (!row) return;
    backend.openHit({ group: row.group, hit: row.hit }).catch(() => undefined);
  }

  async function copy(row: Row | undefined) {
    if (!row) return;
    try {
      const message = await backend.transcriptMessage(
        row.group.session.source,
        row.hit.sessionId,
        row.hit.order,
      );
      // What leaves the app has its likely secrets masked (NFR-13).
      const text = await backend.maskSecrets(
        messageText(message, row.hit.part),
      );
      await navigator.clipboard.writeText(text);
      setCopied("Copied the message.");
    } catch {
      setCopied("The message could not be copied.");
    }
  }

  /** Resumes the session `row` is listed under in the terminal (US-27). */
  async function resume(row: Row | undefined) {
    if (!row) return;
    const session = row.group.session;
    const blocked = resumeBlocked(session);
    if (blocked) {
      setCopied(blocked);
      return;
    }
    try {
      await backend.resumeSession(session.source, session.id);
      backend.hidePanel().catch(() => undefined);
    } catch (reason) {
      setCopied(BridgeError.from("resumeSession", reason).message);
    }
  }

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    const input = event.currentTarget;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      if (rows.length === 0) return;
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      setCursor({
        for: results,
        at: (active + step + rows.length) % rows.length,
      });
    } else if (event.key === "Enter" && event.metaKey) {
      event.preventDefault();
      void resume(rows[active]);
    } else if (event.key === "Enter") {
      event.preventDefault();
      open(rows[active]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      backend.hidePanel().catch(() => undefined);
    } else if (
      event.key === "c" &&
      event.metaKey &&
      input.selectionStart === input.selectionEnd
    ) {
      // With text selected in the field, Cmd+C copies that instead.
      event.preventDefault();
      void copy(rows[active]);
    }
  }

  const searching = query.trim() !== "" || chips.length > 0;

  return (
    <div className="panel" role="dialog" aria-label="Quick search">
      <div className="panel__field">
        <SearchBar
          field={field}
          text={text}
          onTextChange={(next) => {
            setText(next);
            setCopied(null);
          }}
          chips={chips}
          onChipsChange={setChips}
          onKeyDown={onKeyDown}
          controls={rows.length > 0 ? "panel-results" : undefined}
          activeDescendant={rows.length > 0 ? rowId(active) : undefined}
        />
      </div>
      {building && (
        <div className="panel__notice">
          <NoticeBanner tone="info">
            The index is still being built, so some sessions are not found yet.
          </NoticeBanner>
        </div>
      )}
      <div className="panel__body">
        {!searching && (
          <EmptyState
            title="Search every session"
            description="Type words from a message. source:codex, project:name, branch:, model:, before: and after: narrow it."
          />
        )}
        {searching && search.status === "failed" && (
          <EmptyState
            title="The search failed"
            description={search.error.message}
          />
        )}
        {searching && search.status === "done" && rows.length === 0 && (
          <EmptyState
            title={
              query.trim()
                ? `No matches for “${query.trim()}”`
                : "No sessions match these filters"
            }
            description={
              chips.length > 0
                ? `Filtered by ${chips.map(chipText).join(", ")}.`
                : "Nothing any session said matches it."
            }
          />
        )}
        {rows.length > 0 && (
          <ul
            id="panel-results"
            className="panel__results"
            role="listbox"
            aria-label="Quick search results"
          >
            {rows.map((row, index) => {
              const session = row.group.session;
              return (
                <li
                  key={`${session.source}:${session.id}`}
                  id={rowId(index)}
                  role="option"
                  aria-selected={index === active}
                  className="panel-hit"
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => open(row)}
                  onMouseMove={() =>
                    index !== active && setCursor({ for: results, at: index })
                  }
                >
                  <span className="panel-hit__head">
                    <SourceBadge source={session.source} />
                    <span className="panel-hit__title">
                      {session.title ?? "Untitled session"}
                    </span>
                    <span className="panel-hit__meta">
                      {session.project}
                      {session.lastActive &&
                        ` · ${formatAgo(session.lastActive)}`}
                    </span>
                  </span>
                  <span className="panel-hit__snippet">
                    <span className="panel-hit__kind">
                      {kindLabel(row.hit.kind, session.source)}
                    </span>
                    {row.hit.snippet.map((piece, at) =>
                      piece.matched ? (
                        <mark key={at} className="panel-hit__match">
                          {piece.text}
                        </mark>
                      ) : (
                        <span key={at}>{piece.text}</span>
                      ),
                    )}
                  </span>
                </li>
              );
            })}
          </ul>
        )}
      </div>
      <footer className="panel__footer">
        <span>
          <kbd>↵</kbd> open
        </span>
        <span>
          <kbd>⌘↵</kbd> resume
        </span>
        <span>
          <kbd>⌘C</kbd> copy
        </span>
        <span>
          <kbd>esc</kbd> close
        </span>
        {copied && (
          <span className="panel__copied" role="status">
            {copied}
          </span>
        )}
      </footer>
    </div>
  );
}
