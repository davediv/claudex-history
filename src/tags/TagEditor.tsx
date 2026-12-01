import { type FormEvent, useId, useState } from "react";

import { type Backend, useCommand } from "../bridge";
import { marksRevision, useRevision } from "../shell/useIndexStatus";
import { Chip } from "../ui/Chip";
import { sameTag, TAG_MAX_CHARS, tagKey } from "./names";
import type { Marks } from "./useMarks";
import "./tags.css";

/** The most tags the field suggests at once. */
const SUGGESTED = 8;

/** Every tag in use, for the field's suggestions. */
const fetchTags = (backend: Backend) => backend.markCounts("everything");

/**
 * A session's tags, each with a way to take it off, and a field that adds
 * one, free-form, suggesting the tags already in use (US-34, D-84). Those
 * are fetched once, and again when a tag changes, and the field narrows
 * them as it is typed.
 */
export function TagEditor({ marks }: { marks: Marks }) {
  const [draft, setDraft] = useState("");
  const listId = useId();
  const held = marks.marks.tags;
  const counts = useCommand(fetchTags, useRevision(marksRevision));
  const inUse = counts.status === "ready" ? counts.data.tags : [];

  async function add(event: FormEvent) {
    event.preventDefault();
    if (draft.trim() === "") return;
    if (await marks.addTag(draft)) setDraft("");
  }

  const typed = tagKey(draft.trim());
  const offered = inUse
    .map((tag) => tag.name)
    .filter(
      (name) =>
        tagKey(name).startsWith(typed) &&
        !held.some((tag) => sameTag(tag, name)),
    )
    .slice(0, SUGGESTED);
  return (
    <div className="tag-editor">
      <ul className="tag-editor__tags" aria-label="Tags">
        {held.map((tag) => (
          <li key={tag}>
            <Chip
              removeLabel={`Remove tag ${tag}`}
              onRemove={() => void marks.removeTag(tag)}
            >
              #{tag}
            </Chip>
          </li>
        ))}
      </ul>
      <form className="tag-editor__add" onSubmit={(event) => void add(event)}>
        <input
          className="tag-editor__field"
          aria-label="Add a tag"
          placeholder="Add a tag"
          list={listId}
          value={draft}
          maxLength={TAG_MAX_CHARS}
          onChange={(event) => setDraft(event.target.value)}
        />
        <datalist id={listId}>
          {offered.map((value) => (
            <option key={value} value={value} />
          ))}
        </datalist>
      </form>
      {marks.problem && (
        <p className="tag-editor__problem" role="alert">
          {marks.problem}
        </p>
      )}
    </div>
  );
}
