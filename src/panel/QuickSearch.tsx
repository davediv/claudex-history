import {
  type KeyboardEvent,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { BridgeError, sessionKey, useBackend } from "../bridge";
import type { PanelHit } from "../bridge/generated/PanelHit";
import { useResume } from "../resume/useResume";
import { resultsOf, searchAnnouncement, TOO_SHORT } from "../search/hits";
import { kindLabel } from "../search/kinds";
import {
  type FilterChip,
  filteredBy,
  OPERATOR_NAMES,
  searchText,
  toFilters,
} from "../search/operators";
import { SearchBar } from "../search/SearchBar";
import { Snippet } from "../search/Snippet";
import { useSearch } from "../search/useSearch";
import { SettingsProvider } from "../settings/SettingsProvider";
import { useIndexRunning } from "../shell/useIndexStatus";
import { Keys } from "../shortcuts/Keys";
import {
  isShortcut,
  type ShortcutId,
  SHORTCUTS,
  shortcutKey,
  UP_DOWN,
} from "../shortcuts/registry";
import { copyText } from "../ui/clipboard";
import { Announcement, EmptyState, NoticeBanner } from "../ui/Feedback";
import { wrap } from "../ui/range";
import { SourceBadge } from "../ui/SourceBadge";
import { formatAgo } from "../ui/time";
import { sessionLabel, sessionPlace, sessionTitle } from "../ui/titles";
import "./panel.css";

/** What the footer last said, and whether it was a failure. */
type Said = { text: string; failed: boolean };

/** The panel's shortcuts its footer shows, each with what it does. */
const FOOTER: readonly [ShortcutId, string][] = [
  ["panelOpen", "open"],
  ["panelResume", "resume"],
  ["panelCopy", "copy"],
  ["panelHide", "hide"],
];

/** What the panel says before anything is typed: every operator, by name. */
const HELP = `Type words from a message. ${OPERATOR_NAMES.slice(0, -1).join(", ")} and ${OPERATOR_NAMES.at(-1)} narrow it.`;

/** The id of the row at `index`, for the field's active descendant. */
function rowId(index: number): string {
  return `panel-hit-${index}`;
}

/**
 * The quick-search panel (US-18, US-19, D-58): a search field with the main
 * window's operators and chips, and the sessions it finds, each by its best
 * hit. The registry's panel shortcuts open the main window on that hit's
 * message, resume its session in the terminal, copy the message, or put the
 * panel away.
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
  // Each session the panel lists, by its best hit.
  const rows: PanelHit[] = (results?.groups ?? []).flatMap((group) =>
    group.hits[0] ? [{ group, hit: group.hits[0] }] : [],
  );
  // The arrows' place, back at the top for each new answer.
  const [cursor, setCursor] = useState({ for: results, at: 0 });
  const active =
    cursor.for === results ? Math.min(cursor.at, rows.length - 1) : 0;
  const [copied, setCopied] = useState<Said | null>(null);
  const resumer = useResume();
  // What the footer says: what the last copy did, or why Resume could not.
  const said: Said | null =
    copied ??
    (resumer.notice?.tone === "error"
      ? { text: resumer.notice.text, failed: true }
      : null);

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

  function open(row: PanelHit | undefined) {
    if (!row) return;
    backend.openHit(row).catch(() => undefined);
  }

  /** Copies `row`'s message; a failure says why, as the core words it. */
  async function copy(row: PanelHit | undefined) {
    if (!row) return;
    try {
      // The core masks its likely secrets, as all that leaves the app
      // (NFR-13).
      const text = await backend.panelCopy(
        row.group.session.source,
        row.hit.sessionId,
        row.hit.order,
        row.hit.part,
      );
      await copyText(text);
      setCopied({ text: "Copied the message.", failed: false });
    } catch (error) {
      setCopied({
        text:
          BridgeError.from("panelCopy", error).message ||
          "The message could not be copied.",
        failed: true,
      });
    }
  }

  /**
   * Resumes the session `row` is listed under in the terminal (US-27), and
   * puts the panel away once it did.
   */
  async function resume(row: PanelHit | undefined) {
    if (!row) return;
    setCopied(null);
    if (await resumer.resume(row.group.session)) {
      backend.hidePanel().catch(() => undefined);
    }
  }

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    const input = event.currentTarget;
    const move = shortcutKey("panelMove", event);
    if (move) {
      if (rows.length === 0) return;
      event.preventDefault();
      setCursor({ for: results, at: wrap(active, UP_DOWN[move], rows.length) });
    } else if (isShortcut("panelResume", event)) {
      event.preventDefault();
      void resume(rows[active]);
    } else if (isShortcut("panelOpen", event)) {
      event.preventDefault();
      open(rows[active]);
    } else if (isShortcut("panelHide", event)) {
      event.preventDefault();
      backend.hidePanel().catch(() => undefined);
    } else if (
      isShortcut("panelCopy", event) &&
      input.selectionStart === input.selectionEnd
    ) {
      // With text selected in the field, the registry's `panelCopy` keys copy
      // that instead.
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
            resumer.clear();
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
        <Announcement text={searching ? searchAnnouncement(search) : ""} />
        {!searching && (
          <EmptyState title="Search every session" description={HELP} />
        )}
        {searching && search.status === "failed" && (
          <EmptyState
            title="The search failed"
            description={search.error.message}
          />
        )}
        {searching &&
          search.status === "done" &&
          rows.length === 0 &&
          (search.results.tooShort ? (
            <EmptyState {...TOO_SHORT} />
          ) : (
            <EmptyState
              title={
                query.trim()
                  ? `No matches for “${query.trim()}”`
                  : "No sessions match these filters"
              }
              description={
                chips.length > 0
                  ? filteredBy(chips)
                  : "Nothing any session said matches it."
              }
            />
          ))}
        {rows.length > 0 && (
          <ul
            id="panel-results"
            className="panel__results"
            role="listbox"
            aria-label="Quick search results"
          >
            {rows.map((row, index) => {
              const session = row.group.session;
              const kind = kindLabel(row.hit.kind, session.source);
              const snippet = row.hit.snippet
                .map((piece) => piece.text)
                .join("");
              return (
                <li
                  key={sessionKey(session)}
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
                  {/* Heard in words; its short forms are only seen. */}
                  <span className="visually-hidden">
                    {`${sessionLabel(session)}; ${kind}: ${snippet}`}
                  </span>
                  <span className="panel-hit__head" aria-hidden="true">
                    <SourceBadge source={session.source} />
                    <span className="panel-hit__title" dir="auto">
                      {sessionTitle(session)}
                    </span>
                    <span className="panel-hit__meta">
                      {[
                        sessionPlace(session),
                        session.lastActive && formatAgo(session.lastActive),
                      ]
                        .filter(Boolean)
                        .join(" · ")}
                    </span>
                  </span>
                  <span className="panel-hit__snippet" aria-hidden="true">
                    <span className="panel-hit__kind">{kind}</span>
                    <Snippet
                      pieces={row.hit.snippet}
                      className="panel-hit__match"
                    />
                  </span>
                </li>
              );
            })}
          </ul>
        )}
      </div>
      <footer className="panel__footer">
        {FOOTER.map(([id, does]) => (
          <span key={id}>
            <Keys keys={SHORTCUTS[id].keys[0]} /> {does}
          </span>
        ))}
        {said && (
          <span
            className="panel__copied"
            role={said.failed ? "alert" : "status"}
          >
            {said.text}
          </span>
        )}
      </footer>
    </div>
  );
}
