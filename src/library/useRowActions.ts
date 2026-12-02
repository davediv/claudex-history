// What a session's row offers, in the library's list and in a project's
// timeline alike (US-27, US-28, US-29, US-33, US-34, US-38): a context menu
// that stars it, edits its tags, resumes it or removes it, Resume itself,
// and what the last of them did. `RowActionsView` shows them.

import {
  type KeyboardEvent,
  type MouseEvent,
  type RefObject,
  useCallback,
  useState,
} from "react";

import type { SessionRow } from "../bridge/generated/SessionRow";
import { resumeMenuItems } from "../resume/resume";
import { useResume } from "../resume/useResume";
import { useMarking } from "../tags/useMarks";
import type { MenuItem } from "../ui/ContextMenu";
import { useContextMenu } from "../ui/menu";
import { useLatest } from "../ui/useLatest";

type RowActionsOptions = {
  /** Selects a row, as asking for its menu does. */
  onSelect: (row: SessionRow) => void;
  /** When given, adds Remove to the menu. */
  onRemove?: (row: SessionRow) => void;
  /**
   * Where focus goes back to once a row's menu or what it opened closes,
   * when the rows do not take focus themselves, such as a listbox's
   * options; the row itself when not given.
   */
  focusHome?: RefObject<HTMLElement | null>;
};

/**
 * The actions of the rows of one list: its open menu and tags dialog, and
 * Resume and the marks with what they last did.
 */
export function useRowActions({
  onSelect,
  onRemove,
  focusHome,
}: RowActionsOptions) {
  const resume = useResume();
  const marking = useMarking();
  const { menu, open, close } = useContextMenu<SessionRow>(focusHome);
  // The row whose tags the person is editing, from its menu (US-34).
  const [tagging, setTagging] = useState<SessionRow | null>(null);
  const select = useLatest(onSelect);
  /**
   * A row's context-menu handler, for a right click or the menu key: it
   * selects the row and opens its menu there. Kept the same between
   * renders, so memoised rows need not render again.
   */
  const openMenu = useCallback(
    (row: SessionRow, event: MouseEvent | KeyboardEvent) => {
      select.current(row);
      open(row, event);
    },
    [select, open],
  );
  return {
    resume,
    marking,
    menu,
    openMenu,
    closeMenu: close,
    tagging,
    setTagging,
    onRemove,
  };
}

export type RowActions = ReturnType<typeof useRowActions>;

/** What `row`'s context menu offers. */
export function rowMenuItems(row: SessionRow, actions: RowActions): MenuItem[] {
  const { marking, onRemove } = actions;
  return [
    {
      label: row.starred ? "Unstar" : "Star",
      onSelect: () => void marking.toggleStar(row),
    },
    { label: "Tags…", onSelect: () => actions.setTagging(row) },
    ...resumeMenuItems(row, actions.resume, "row"),
    ...(onRemove
      ? [
          {
            label: "Remove from Claudex History…",
            onSelect: () => onRemove(row),
          },
        ]
      : []),
  ];
}
