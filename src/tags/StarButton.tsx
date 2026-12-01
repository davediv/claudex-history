import { IconButton } from "../ui/Button";
import { StarIcon } from "../ui/icons";

/** A star, filled once the session is starred: a toggle (US-33). */
export function StarButton({
  starred,
  onToggle,
}: {
  starred: boolean;
  onToggle: () => void;
}) {
  return (
    <IconButton
      className={starred ? "star star--on" : "star"}
      label="Star"
      aria-pressed={starred}
      title={starred ? "Starred: press to unstar" : "Star this session"}
      icon={<StarIcon filled={starred} />}
      onClick={onToggle}
    />
  );
}
