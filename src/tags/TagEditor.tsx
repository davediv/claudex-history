import { type FormEvent, useEffect, useId, useState } from "react";

import { useBackend } from "../bridge";
import type { Marks } from "./useMarks";
import "./tags.css";

/**
 * A session's tags, each with a way to take it off, and a field that adds
 * one, free-form, suggesting the tags already in use (US-34, D-84).
 */
export function TagEditor({ marks }: { marks: Marks }) {
  const backend = useBackend();
  const [draft, setDraft] = useState("");
  const [suggested, setSuggested] = useState<string[]>([]);
  const listId = useId();
  const held = marks.marks.tags;

  useEffect(() => {
    let live = true;
    backend.chipValues("tag", draft.trim()).then(
      (values) => live && setSuggested(values),
      () => live && setSuggested([]),
    );
    return () => {
      live = false;
    };
  }, [backend, draft]);

  async function add(event: FormEvent) {
    event.preventDefault();
    if (draft.trim() === "") return;
    if (await marks.addTag(draft)) setDraft("");
  }

  const offered = suggested.filter(
    (value) => !held.some((tag) => tag.toLowerCase() === value.toLowerCase()),
  );
  return (
    <div className="tag-editor">
      <ul className="tag-editor__tags" aria-label="Tags">
        {held.map((tag) => (
          <li key={tag} className="chip tag-editor__tag">
            <span className="chip__label">#{tag}</span>
            <button
              type="button"
              className="tag-editor__remove"
              aria-label={`Remove tag ${tag}`}
              title={`Remove tag ${tag}`}
              onClick={() => void marks.removeTag(tag)}
            >
              ×
            </button>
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
          maxLength={64}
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
