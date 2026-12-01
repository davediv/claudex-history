// What Resume needs to know of a session (US-27, D-82), and the menu items
// that resume it, which the transcript's Resume button and the rows' menus
// share. Whether it can be resumed is the core's rule: rows and the
// transcript's header carry its answer.

import type { Source } from "../bridge/generated/Source";
import type { MenuItem } from "../ui/ContextMenu";
import type { ResumeActions } from "./useResume";

/** A session as Resume needs to know it. */
export type Resumable = {
  source: Source;
  id: string;
  /** Why Resume and Open in desktop app are off for it; null when on. */
  resumeBlocked: string | null;
};

/**
 * The menu items that resume `session` by `actions`: in a row's menu,
 * Resume, Open in desktop app and Copy resume command; beside the Resume
 * button, the last two. A session that cannot be resumed keeps them
 * reachable, so they say why (D-82).
 */
export function resumeMenuItems(
  session: Resumable,
  actions: ResumeActions,
  where: "row" | "button",
): MenuItem[] {
  const disabled = session.resumeBlocked;
  const others: MenuItem[] = [
    {
      label: "Open in desktop app",
      disabled,
      onSelect: () => void actions.openInDesktop(session),
    },
    {
      label: where === "row" ? "Copy resume command" : "Copy command",
      disabled,
      onSelect: () => void actions.copyCommand(session),
    },
  ];
  return where === "row"
    ? [
        {
          label: "Resume",
          disabled,
          onSelect: () => void actions.resume(session),
        },
        ...others,
      ]
    : others;
}
