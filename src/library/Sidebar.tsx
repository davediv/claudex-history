import { type KeyboardEvent, type MouseEvent, useCallback } from "react";

import { type Backend, useCommand } from "../bridge";
import type { ProjectSummary } from "../bridge/generated/ProjectSummary";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import { indexRevision, useRevision } from "../shell/useIndexStatus";
import { ContextMenu } from "../ui/ContextMenu";
import { menuHandlers, useContextMenu } from "../ui/menu";
import { ALL, type Place, samePlace } from "./collection";

type SidebarProps = {
  /** The library filter, which the counts follow (D-57). */
  filter: SessionFilter;
  /** Where the main area is, which its entry shows as current. */
  place: Place;
  onSelect: (place: Place) => void;
  /**
   * Asks to keep a project out of the app, from its entry's context menu
   * (US-39).
   */
  onExclude?: (project: ProjectSummary) => void;
};

const STARRED: Place = { kind: "starred" };
const STATS: Place = { kind: "stats" };

/**
 * The sidebar's entries: All, Starred and Stats, then every project, most
 * recently active first, then every tag in use, each with how many sessions
 * the filter lists in it (US-08, US-25, US-34). Selecting one changes the
 * middle pane.
 */
export function Sidebar({ filter, place, onSelect, onExclude }: SidebarProps) {
  // A star or a tag changes the counts too.
  const revision = useRevision(indexRevision);
  const fetchMarks = useCallback(
    (backend: Backend) => backend.markCounts(filter),
    [filter],
  );
  const marks = useCommand(fetchMarks, revision);
  const counts = marks.status === "ready" ? marks.data : null;
  // A project's context menu, focus going back to its entry as it closes.
  const { menu, open, close } = useContextMenu<ProjectSummary>();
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
            current={samePlace(place, ALL)}
            onSelect={() => onSelect(ALL)}
          />
        </li>
        <li>
          <SidebarItem
            label="Starred"
            count={counts?.starred}
            current={samePlace(place, STARRED)}
            onSelect={() => onSelect(STARRED)}
          />
        </li>
        <li>
          <SidebarItem
            label="Stats"
            current={samePlace(place, STATS)}
            onSelect={() => onSelect(STATS)}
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
                current={samePlace(place, { kind: "project", id: entry.id })}
                onSelect={() => onSelect({ kind: "project", id: entry.id })}
                onMenu={onExclude && ((event) => open(entry, event))}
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
                current={samePlace(place, { kind: "tag", tag: tag.name })}
                onSelect={() => onSelect({ kind: "tag", tag: tag.name })}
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
          label={menu.item.name}
          items={[
            {
              label: "Exclude project…",
              onSelect: () => onExclude(menu.item),
            },
          ]}
          onClose={close}
          returnFocus={menu.returnFocus}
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
      {...(onMenu && menuHandlers(onMenu))}
    >
      <span className="sidebar__label">{label}</span>
      {count !== undefined && <span className="meta">{count}</span>}
    </button>
  );
}
