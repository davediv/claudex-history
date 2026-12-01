import {
  type KeyboardEvent,
  type MouseEvent,
  useCallback,
  useState,
} from "react";

import { type Backend, useCommand } from "../bridge";
import type { ProjectSummary } from "../bridge/generated/ProjectSummary";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import type { Collection } from "./collection";
import { indexRevision, useIndexStatus } from "../shell/useIndexStatus";
import { useMarksRevision } from "../tags/marks";
import { ContextMenu } from "../ui/ContextMenu";

type SidebarProps = {
  /** The library filter, which the counts follow (D-57). */
  filter: SessionFilter;
  /** The project the list is narrowed to, or null for All. */
  project: number | null;
  onSelectProject: (project: number | null) => void;
  /** The collection the list is narrowed to, if any. */
  collection?: Collection | null;
  onSelectCollection?: (collection: Collection) => void;
  /** Whether the stats screen is open in the main area (D-109). */
  statsOpen?: boolean;
  onOpenStats?: () => void;
  /**
   * Asks to keep a project out of the app, from its entry's context menu
   * (US-39).
   */
  onExclude?: (project: ProjectSummary) => void;
};

/** A project's context menu, open where it was asked for. */
type ProjectMenu = { project: ProjectSummary; x: number; y: number };

/**
 * Where a context menu opens: at the pointer for a click, under the entry
 * for the keyboard's menu key or Shift+F10.
 */
function menuPoint(event: MouseEvent | KeyboardEvent): {
  x: number;
  y: number;
} {
  if ("clientX" in event && (event.clientX || event.clientY)) {
    return { x: event.clientX, y: event.clientY };
  }
  const box = (event.currentTarget as HTMLElement).getBoundingClientRect();
  return { x: box.left + 16, y: box.bottom };
}

/**
 * The sidebar's entries: All, Starred and Stats, then every project, most
 * recently active first, then every tag in use, each with how many sessions
 * the filter lists in it (US-08, US-25, US-34). Selecting one changes the
 * middle pane.
 */
export function Sidebar({
  filter,
  project,
  onSelectProject,
  collection = null,
  onSelectCollection,
  statsOpen = false,
  onOpenStats,
  onExclude,
}: SidebarProps) {
  const revision = indexRevision(useIndexStatus());
  const marksRevision = useMarksRevision();
  const fetchMarks = useCallback(
    (backend: Backend) => backend.markCounts(filter),
    [filter],
  );
  const marks = useCommand(fetchMarks, `${revision}:${marksRevision}`);
  const counts = marks.status === "ready" ? marks.data : null;
  const [menu, setMenu] = useState<ProjectMenu | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const fetchProjects = useCallback(
    (backend: Backend) => backend.projects(filter),
    [filter],
  );
  // Without the list the sidebar keeps what it showed; the library works.
  const projects = useCommand(fetchProjects, revision);
  const list = projects.status === "ready" ? projects.data : null;

  return (
    <>
      <ul className="sidebar__items">
        <li>
          <SidebarItem
            label="All"
            count={list?.all}
            current={!statsOpen && project === null && collection === null}
            onSelect={() => onSelectProject(null)}
          />
        </li>
        <li>
          <SidebarItem
            label="Starred"
            count={counts?.starred}
            current={!statsOpen && collection?.kind === "starred"}
            onSelect={() => onSelectCollection?.({ kind: "starred" })}
          />
        </li>
        <li>
          <SidebarItem
            label="Stats"
            current={statsOpen}
            onSelect={onOpenStats}
          />
        </li>
      </ul>
      <h2 className="sidebar__heading" id="sidebar-projects">
        Projects
      </h2>
      {list && list.projects.length > 0 ? (
        <ul className="sidebar__items" aria-labelledby="sidebar-projects">
          {list.projects.map((entry) => (
            <li key={entry.id}>
              <SidebarItem
                label={entry.name}
                count={entry.sessions}
                title={[entry.root, entry.remote].filter(Boolean).join("\n")}
                current={!statsOpen && project === entry.id}
                onSelect={() => onSelectProject(entry.id)}
                onMenu={
                  onExclude &&
                  ((event) => setMenu({ project: entry, ...menuPoint(event) }))
                }
              />
            </li>
          ))}
        </ul>
      ) : (
        <p className="sidebar__note">
          Projects appear once sessions are indexed.
        </p>
      )}
      <h2 className="sidebar__heading" id="sidebar-tags">
        Tags
      </h2>
      {counts && counts.tags.length > 0 ? (
        <ul className="sidebar__items" aria-labelledby="sidebar-tags">
          {counts.tags.map((tag) => (
            <li key={tag.name}>
              <SidebarItem
                label={`#${tag.name}`}
                count={tag.sessions}
                current={
                  !statsOpen &&
                  collection?.kind === "tag" &&
                  collection.tag.toLowerCase() === tag.name.toLowerCase()
                }
                onSelect={() =>
                  onSelectCollection?.({ kind: "tag", tag: tag.name })
                }
              />
            </li>
          ))}
        </ul>
      ) : (
        <p className="sidebar__note">No tags yet.</p>
      )}
      {menu && onExclude && (
        <ContextMenu
          at={menu}
          label={menu.project.name}
          items={[
            {
              label: "Exclude project…",
              onSelect: () => onExclude(menu.project),
            },
          ]}
          onClose={closeMenu}
        />
      )}
    </>
  );
}

type SidebarItemProps = {
  label: string;
  /** How many sessions it holds under the filter, once known. */
  count?: number;
  title?: string;
  current?: boolean;
  onSelect?: () => void;
  /** Opens the entry's context menu. */
  onMenu?: (event: MouseEvent | KeyboardEvent) => void;
};

function SidebarItem({
  label,
  count,
  title,
  current = false,
  onSelect,
  onMenu,
}: SidebarItemProps) {
  return (
    <button
      type="button"
      className="sidebar__item"
      aria-current={current ? "page" : undefined}
      title={title}
      aria-haspopup={onMenu ? "menu" : undefined}
      onClick={onSelect}
      onContextMenu={
        onMenu &&
        ((event) => {
          event.preventDefault();
          onMenu(event);
        })
      }
      onKeyDown={
        onMenu &&
        ((event) => {
          if (
            event.key === "ContextMenu" ||
            (event.shiftKey && event.key === "F10")
          ) {
            event.preventDefault();
            onMenu(event);
          }
        })
      }
    >
      <span className="sidebar__label">{label}</span>
      {count !== undefined && <span className="meta">{count}</span>}
    </button>
  );
}
