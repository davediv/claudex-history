import {
  type CSSProperties,
  type KeyboardEvent as ReactKeyboardEvent,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { type Backend, sessionKey, useCommand, useCoreEvent } from "../bridge";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { ProjectSummary } from "../bridge/generated/ProjectSummary";
import type { SessionRow } from "../bridge/generated/SessionRow";
import { SessionList } from "../library/SessionList";
import { type Collection, collectionChips } from "../library/collection";
import { ProjectTimeline } from "../library/ProjectTimeline";
import { Sidebar } from "../library/Sidebar";
import { Stats } from "../stats/Stats";
import { IconButton } from "../ui/Button";
import { EmptyState, NoticeBanner } from "../ui/Feedback";
import { SettingsIcon, SidebarIcon } from "../ui/icons";
import { SettingsDialog } from "../settings/Settings";
import { ExcludeProjectDialog } from "../privacy/ExcludeProjectDialog";
import type { SearchOrder } from "../bridge/generated/SearchOrder";
import { hitId, type ListedHit, listedHits } from "../search/hits";
import { type FilterChip, searchText, toFilters } from "../search/operators";
import { SearchBar } from "../search/SearchBar";
import { SearchPane } from "../search/SearchPane";
import { useSearch } from "../search/useSearch";
import type { SearchTarget } from "../transcript/target";
import { useIndexRunning } from "./useIndexStatus";
import { RemoveSessionDialog } from "../privacy/RemoveSessionDialog";
import { SettingsProvider } from "../settings/SettingsProvider";
import { Transcript } from "../transcript/Transcript";
import {
  LIST,
  type Layout,
  loadLayout,
  resize,
  saveLayout,
  SIDEBAR,
  toggleSidebar,
} from "./layout";
import { IndexProgress } from "./IndexProgress";
import { PaneDivider } from "./PaneDivider";
import "./shell.css";

/** Whether `event` is Cmd with `key` and no other modifier but `ctrl`. */
function isCommand(event: KeyboardEvent, key: string, ctrl = false): boolean {
  return (
    event.metaKey &&
    event.ctrlKey === ctrl &&
    !event.altKey &&
    !event.shiftKey &&
    event.key.toLowerCase() === key
  );
}

/** Ctrl+Cmd+S shows or hides the sidebar, as in macOS's own apps. */
const isToggleSidebar = (event: KeyboardEvent) => isCommand(event, "s", true);

/** Cmd+K focuses the search field (D-88). */
const isFocusSearch = (event: KeyboardEvent) => isCommand(event, "k");

/** Cmd+, opens settings, as in every Mac app (D-109). */
const isOpenSettings = (event: KeyboardEvent) => isCommand(event, ",");

const libraryProblem = (backend: Backend) => backend.libraryProblem();

/**
 * The main window: a search field across the top, then the sidebar, the list
 * and the detail pane (D-33). The panes resize by their dividers, the sidebar
 * collapses, and the layout is remembered (D-89).
 */
export function AppShell() {
  const [layout, setLayout] = useState<Layout>(() => loadLayout());
  const library = useCommand(libraryProblem);
  // The filter governs every list of sessions (D-57); it starts at Mine.
  const [filter, setFilter] = useState<SessionFilter>("mine");
  const [project, setProject] = useState<number | null>(null);
  // Starred or a tag, chosen in the sidebar instead of a project.
  const [collection, setCollection] = useState<Collection | null>(null);
  // The stats screen, opened from the sidebar into the main area (D-109).
  const [statsOpen, setStatsOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  // The session the person asked to remove, while they confirm (US-38).
  const [removing, setRemoving] = useState<SessionRow | null>(null);
  // The project the person asked to exclude, while they confirm (US-39).
  const [excluding, setExcluding] = useState<ProjectSummary | null>(null);
  const [selected, setSelected] = useState<{
    row: SessionRow;
    /** When it was chosen, for the transcript's timing log (NFR-03). */
    at: number;
  } | null>(null);
  // A search replaces the list while its field holds text (US-14).
  const [query, setQuery] = useState("");
  // Chips narrow the search, or the list when there is no query (US-17).
  const [chips, setChips] = useState<FilterChip[]>([]);
  const chipFilters = useMemo(() => toFilters(chips), [chips]);
  // The list is narrowed by the sidebar's collection too.
  const listChips = useMemo(
    () => [...chips, ...collectionChips(collection)],
    [chips, collection],
  );
  const [order, setOrder] = useState<SearchOrder>("relevance");
  // Off by default; it holds as set while the app runs (US-16).
  const [includeTools, setIncludeTools] = useState(false);
  const [activeHit, setActiveHit] = useState(0);
  const searchField = useRef<HTMLInputElement>(null);
  // An operator still being typed is a chip in the making, not text.
  const text = searchText(query);
  const search = useSearch(text, filter, order, chipFilters, includeTools);
  const hits = listedHits(search);
  const searching = text.trim() !== "";
  // A search shows its hits in the list, so it puts the stats away.
  const showStats = statsOpen && !searching;
  const indexing = useIndexRunning();
  // Each new answer starts at its best hit.
  const answer = search.status === "done" ? search.results : null;
  const [answered, setAnswered] = useState(answer);
  if (answer && answered !== answer) {
    setAnswered(answer);
    setActiveHit(0);
  }
  // The message a search hit opened the transcript on (US-15).
  const [target, setTarget] = useState<SearchTarget | null>(null);
  // Kept the same between renders, so the list's rows need not render again.
  const select = useCallback((row: SessionRow) => {
    setTarget(null);
    setSelected({ row, at: performance.now() });
  }, []);

  useEffect(() => saveLayout(layout), [layout]);

  // The menu bar menu's Settings item opens settings here (D-109).
  useCoreEvent("show", (view) => {
    if (view === "settings") setSettingsOpen(true);
  });

  // A hit chosen in the quick-search panel opens here, on its message
  // (US-19).
  useCoreEvent("openHit", ({ group, hit }) => {
    setSettingsOpen(false);
    openHit({ group, hit, index: 0 });
  });

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (isToggleSidebar(event)) {
        event.preventDefault();
        setLayout(toggleSidebar);
      } else if (isOpenSettings(event)) {
        event.preventDefault();
        setSettingsOpen(true);
      } else if (isFocusSearch(event)) {
        event.preventDefault();
        searchField.current?.focus();
        searchField.current?.select();
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  /**
   * Opens a hit on its message, highlighted: in the open transcript when
   * the hit is in its session, without reading it again.
   */
  function openHit({ group, hit }: ListedHit) {
    const row = group.session;
    if (!selected || sessionKey(selected.row) !== sessionKey(row)) {
      setSelected({ row, at: performance.now() });
    }
    setTarget({
      sessionId: hit.sessionId,
      order: hit.order,
      part: hit.part,
      needle:
        hit.snippet.find((piece) => piece.matched)?.text.toLowerCase() ?? "",
    });
  }

  /**
   * Clears the search and its chips, and the highlight it left in the
   * transcript.
   */
  function clearSearch() {
    setQuery("");
    setChips([]);
    setTarget(null);
  }

  /** The search field's keys: arrows move through the hits, Enter opens
   * one, and Esc clears the search and returns to the list. */
  function onSearchKeyDown(event: ReactKeyboardEvent<HTMLInputElement>) {
    if (event.defaultPrevented) return;
    if (event.key === "Escape") {
      event.preventDefault();
      clearSearch();
      return;
    }
    if (!searching || hits.length === 0) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      setActiveHit((at) => Math.min(Math.max(at + step, 0), hits.length - 1));
    } else if (event.key === "Enter") {
      event.preventDefault();
      const entry = hits[activeHit];
      if (entry) openHit(entry);
    }
  }

  function resizePane(pane: "sidebar" | "list", width: number) {
    setLayout((current) => resize(current, pane, width));
  }

  const collapsed = layout.sidebarCollapsed;
  const widths = {
    "--sidebar-width": `${layout.sidebar}px`,
    "--list-width": `${layout.list}px`,
    "--list-min": `${LIST.min}px`,
  } as CSSProperties;

  return (
    <SettingsProvider>
      <div className="shell">
        <header className="shell__top">
          <IconButton
            label={collapsed ? "Show sidebar" : "Hide sidebar"}
            icon={<SidebarIcon />}
            aria-expanded={!collapsed}
            aria-controls="sidebar"
            aria-keyshortcuts="Control+Meta+S"
            onClick={() => setLayout(toggleSidebar)}
          />
          <SearchBar
            field={searchField}
            text={query}
            onTextChange={(text) => {
              setQuery(text);
              if (text.trim() === "") setTarget(null);
            }}
            chips={chips}
            onChipsChange={setChips}
            onKeyDown={onSearchKeyDown}
            controls={searching ? "search-results" : undefined}
            activeDescendant={
              searching && hits[activeHit] ? hitId(activeHit) : undefined
            }
          />
          <IconButton
            label="Settings"
            icon={<SettingsIcon />}
            aria-haspopup="dialog"
            aria-keyshortcuts="Meta+,"
            onClick={() => setSettingsOpen(true)}
          />
        </header>

        {library.status === "ready" && library.data && (
          <div className="shell__notice">
            <NoticeBanner
              tone="error"
              title="Claudex History can't open its library"
            >
              {library.data}
            </NoticeBanner>
          </div>
        )}

        <div
          className="shell__panes"
          data-sidebar={collapsed ? "collapsed" : "open"}
          style={widths}
        >
          <nav
            id="sidebar"
            className="pane pane--sidebar"
            aria-label="Sidebar"
            hidden={collapsed}
          >
            <Sidebar
              filter={filter}
              project={project}
              onSelectProject={(chosen) => {
                setProject(chosen);
                setCollection(null);
                setStatsOpen(false);
              }}
              collection={collection}
              onSelectCollection={(chosen) => {
                setCollection(chosen);
                setProject(null);
                setStatsOpen(false);
              }}
              statsOpen={showStats}
              onOpenStats={() => setStatsOpen(true)}
              onExclude={setExcluding}
            />
          </nav>
          {!collapsed && (
            <PaneDivider
              label="Resize sidebar"
              width={layout.sidebar}
              min={SIDEBAR.min}
              max={SIDEBAR.max}
              onResize={(width) => resizePane("sidebar", width)}
            />
          )}

          {showStats ? (
            <section className="pane pane--stats" aria-label="Stats">
              <Stats />
            </section>
          ) : (
            <>
              <section
                className="pane pane--list"
                aria-label={searching ? "Search results" : "Sessions"}
              >
                {searching ? (
                  <SearchPane
                    query={text}
                    filter={filter}
                    order={order}
                    onOrderChange={setOrder}
                    includeTools={includeTools}
                    onIncludeToolsChange={setIncludeTools}
                    state={search}
                    hits={hits}
                    chips={chips}
                    partial={indexing}
                    active={activeHit}
                    onOpen={(entry) => {
                      setActiveHit(entry.index);
                      openHit(entry);
                    }}
                  />
                ) : (
                  <>
                    <IndexProgress />
                    {project === null ? (
                      <SessionList
                        filter={filter}
                        onFilterChange={setFilter}
                        project={project}
                        chips={listChips}
                        selected={selected && sessionKey(selected.row)}
                        onSelect={select}
                        onRemove={setRemoving}
                      />
                    ) : (
                      // A project shows as one timeline (US-26); its branch
                      // filter starts over for each project.
                      <ProjectTimeline
                        key={project}
                        project={project}
                        filter={filter}
                        onFilterChange={setFilter}
                        chips={chips}
                        selected={selected && sessionKey(selected.row)}
                        onSelect={select}
                      />
                    )}
                  </>
                )}
              </section>
              <PaneDivider
                label="Resize session list"
                width={layout.list}
                min={LIST.min}
                max={LIST.max}
                onResize={(width) => resizePane("list", width)}
              />

              <section
                className="pane pane--detail"
                aria-label="Transcript"
                // An open transcript's messages take focus instead.
                tabIndex={selected ? undefined : 0}
              >
                {selected ? (
                  <Transcript
                    key={sessionKey(selected.row)}
                    source={selected.row.source}
                    id={selected.row.id}
                    openedAt={selected.at}
                    onRemove={() => setRemoving(selected.row)}
                    target={target}
                  />
                ) : (
                  <EmptyState
                    title="No session open"
                    description="Choose a session to read its transcript."
                  />
                )}
              </section>
            </>
          )}
        </div>
        {excluding && (
          <ExcludeProjectDialog
            project={excluding}
            onCancel={() => setExcluding(null)}
            onExcluded={(gone) => {
              setExcluding(null);
              setProject((current) => (current === gone.id ? null : current));
              setSelected((current) =>
                current?.row.projectId === gone.id ? null : current,
              );
            }}
          />
        )}
        {removing && (
          <RemoveSessionDialog
            session={removing}
            onCancel={() => setRemoving(null)}
            onRemoved={(gone) => {
              setRemoving(null);
              setSelected((current) =>
                current && sessionKey(current.row) === sessionKey(gone)
                  ? null
                  : current,
              );
            }}
          />
        )}
        {settingsOpen && (
          <SettingsDialog onClose={() => setSettingsOpen(false)} />
        )}
      </div>
    </SettingsProvider>
  );
}
