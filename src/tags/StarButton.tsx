import { IconButton } from "../ui/Button";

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

/** A five-pointed star, outlined or filled. */
export function StarIcon({ filled }: { filled: boolean }) {
  return (
    <svg
      className="icon"
      viewBox="0 0 16 16"
      fill={filled ? "currentColor" : "none"}
      stroke="currentColor"
      strokeWidth="1.3"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      <path d="M8 1.8l1.9 3.9 4.3.6-3.1 3 .7 4.3L8 11.6l-3.8 2 .7-4.3-3.1-3 4.3-.6z" />
    </svg>
  );
}
