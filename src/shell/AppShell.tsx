import { type CSSProperties, useEffect, useState } from "react";

import { type Backend, useCommand } from "../bridge";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { SessionRow } from "../bridge/generated/SessionRow";
import { sessionKey } from "../library/pager";
import { SessionList } from "../library/SessionList";
import { IconButton } from "../ui/Button";
import { EmptyState, NoticeBanner } from "../ui/Feedback";
import { SearchIcon, SidebarIcon } from "../ui/icons";
import { SourceBadge } from "../ui/SourceBadge";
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

/** Ctrl+Cmd+S shows or hides the sidebar, as in macOS's own apps. */
function isToggleSidebar(event: KeyboardEvent): boolean {
  return (
    event.metaKey &&
    event.ctrlKey &&
    !event.altKey &&
    !event.shiftKey &&
    event.key.toLowerCase() === "s"
  );
}

const SIDEBAR_ITEMS = ["All sessions", "Starred", "Stats"];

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
  const [selected, setSelected] = useState<SessionRow | null>(null);

  useEffect(() => saveLayout(layout), [layout]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (isToggleSidebar(event)) {
        event.preventDefault();
        setLayout(toggleSidebar);
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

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
        <label className="shell__search">
          <SearchIcon />
          <span className="visually-hidden">Search</span>
          <input type="search" placeholder="Search across everything…" />
        </label>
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
          <ul className="sidebar__items">
            {SIDEBAR_ITEMS.map((item) => (
              <li key={item}>
                <button type="button" className="sidebar__item">
                  {item}
                </button>
              </li>
            ))}
          </ul>
          <h2 className="sidebar__heading">Projects</h2>
          <p className="sidebar__note">
            Projects appear once sessions are indexed.
          </p>
          <h2 className="sidebar__heading">Tags</h2>
          <p className="sidebar__note">No tags yet.</p>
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

        <section className="pane pane--list" aria-label="Sessions">
          <IndexProgress />
          <SessionList
            filter={filter}
            onFilterChange={setFilter}
            selected={selected && sessionKey(selected)}
            onSelect={setSelected}
          />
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
          tabIndex={0}
        >
          {selected ? (
            <SelectedSession row={selected} />
          ) : (
            <EmptyState
              title="No session open"
              description="Choose a session to read its transcript."
            />
          )}
        </section>
      </div>
    </div>
  );
}

/** The session chosen in the list, as the detail pane names it. */
function SelectedSession({ row }: { row: SessionRow }) {
  return (
    <header className="selected-session">
      <h2 className="selected-session__title">
        {row.title ?? "Untitled session"}
      </h2>
      <p className="selected-session__meta">
        <SourceBadge source={row.source} />
        {[row.folder, row.branch].filter(Boolean).join(" · ")}
      </p>
    </header>
  );
}
