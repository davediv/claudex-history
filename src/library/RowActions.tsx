import { ResumeMessage } from "../resume/ResumeButton";
import { TagsDialog } from "../tags/TagsDialog";
import { ContextMenu } from "../ui/ContextMenu";
import { Problem } from "../ui/Feedback";
import { sessionTitle } from "../ui/titles";
import { type RowActions, rowMenuItems } from "./useRowActions";

/**
 * The open row menu and tags dialog of a list's `actions`, and, in an
 * element of `className`, what the last of them did: why a star could not
 * be changed, and what Resume said.
 */
export function RowActionsView({
  actions,
  className,
}: {
  actions: RowActions;
  className: string;
}) {
  const { menu, tagging } = actions;
  return (
    <>
      {menu && (
        <ContextMenu
          at={menu}
          label={sessionTitle(menu.item)}
          items={rowMenuItems(menu.item, actions)}
          onClose={actions.closeMenu}
          returnFocus={menu.returnFocus}
        />
      )}
      {tagging && (
        <TagsDialog row={tagging} onClose={() => actions.setTagging(null)} />
      )}
      <div className={className}>
        <Problem
          title="The star could not be changed"
          problem={actions.marking.problem}
        />
        <ResumeMessage session={null} actions={actions.resume} />
      </div>
    </>
  );
}
