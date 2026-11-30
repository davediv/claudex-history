import { useEffect, useState } from "react";

import { useBackend } from "../bridge";
import type { ProjectList } from "../bridge/generated/ProjectList";
import type { SessionFilter } from "../bridge/generated/SessionFilter";
import { indexRevision, useIndexStatus } from "../shell/useIndexStatus";

type SidebarProps = {
  /** The library filter, which the counts follow (D-57). */
  filter: SessionFilter;
  /** The project the list is narrowed to, or null for All. */
  project: number | null;
  onSelectProject: (project: number | null) => void;
};

/**
 * The sidebar's entries: All, Starred and Stats, then every project, most
 * recently active first, each with how many sessions the filter lists in it
 * (US-08, US-25). Selecting one changes the middle pane.
 */
export function Sidebar({ filter, project, onSelectProject }: SidebarProps) {
  const backend = useBackend();
  const revision = indexRevision(useIndexStatus());
  const [list, setList] = useState<ProjectList | null>(null);

  useEffect(() => {
    let live = true;
    backend.projects(filter).then(
      (next) => live && setList(next),
      // Without the list the sidebar keeps what it showed; the library works.
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [backend, filter, revision]);

  return (
    <>
      <ul className="sidebar__items">
        <li>
          <SidebarItem
            label="All"
            count={list?.all}
            current={project === null}
            onSelect={() => onSelectProject(null)}
          />
        </li>
        <li>
          <SidebarItem label="Starred" />
        </li>
        <li>
          <SidebarItem label="Stats" />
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
                current={project === entry.id}
                onSelect={() => onSelectProject(entry.id)}
              />
            </li>
          ))}
        </ul>
      ) : (
        <p className="sidebar__note">
          Projects appear once sessions are indexed.
        </p>
      )}
      <h2 className="sidebar__heading">Tags</h2>
      <p className="sidebar__note">No tags yet.</p>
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
};

function SidebarItem({
  label,
  count,
  title,
  current = false,
  onSelect,
}: SidebarItemProps) {
  return (
    <button
      type="button"
      className="sidebar__item"
      aria-current={current ? "page" : undefined}
      title={title}
      onClick={onSelect}
    >
      <span className="sidebar__label">{label}</span>
      {count !== undefined && <span className="meta">{count}</span>}
    </button>
  );
}
