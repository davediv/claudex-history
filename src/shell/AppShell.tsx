import { type CSSProperties, useEffect, useRef, useState } from "react";

import { IconButton } from "../ui/Button";
import { EmptyState } from "../ui/Feedback";
import { SearchIcon, SidebarIcon } from "../ui/icons";
import {
  LIST,
  type Layout,
  loadLayout,
  resize,
  saveLayout,
  SIDEBAR,
} from "./layout";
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

/**
 * The main window: a search field across the top, then the sidebar, the list
 * and the detail pane (D-33). The panes resize by their dividers, the sidebar
 * collapses, and the layout is remembered (D-89).
 */
export function AppShell() {
  const [layout, setLayout] = useState<Layout>(() => loadLayout());
  const panes = useRef<HTMLDivElement>(null);

  useEffect(() => saveLayout(layout), [layout]);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (isToggleSidebar(event)) {
        event.preventDefault();
        setLayout((current) => ({
          ...current,
          sidebarCollapsed: !current.sidebarCollapsed,
        }));
      }
    }
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  function resizePane(pane: "sidebar" | "list", width: number) {
    setLayout((current) =>
      resize(current, pane, width, panes.current?.clientWidth ?? 0),
    );
  }

  const collapsed = layout.sidebarCollapsed;
  const widths = {
    "--sidebar-width": `${layout.sidebar}px`,
    "--list-width": `${layout.list}px`,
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
          onClick={() =>
            setLayout((current) => ({
              ...current,
              sidebarCollapsed: !collapsed,
            }))
          }
        />
        <label className="shell__search">
          <SearchIcon />
          <span className="visually-hidden">Search</span>
          <input type="search" placeholder="Search across everything…" />
        </label>
      </header>

      <div
        ref={panes}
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

        <section className="pane pane--list" aria-label="Sessions" tabIndex={0}>
          <EmptyState
            title="No sessions yet"
            description="Sessions from Claude Code and Codex appear here once they are indexed."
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
          <EmptyState
            title="No session open"
            description="Choose a session to read its transcript."
          />
        </section>
      </div>
    </div>
  );
}
