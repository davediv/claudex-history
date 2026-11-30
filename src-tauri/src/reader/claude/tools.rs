//! Claude Code's tools: how each is named across sources, what a call acted
//! on, the files it changed, and what it returned.

use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::model::{DiffHunk, DiffLine, FileChange, FileEdit, Image, ToolName};
use crate::reader::str_at;

/// The input fields that may say what a tool with no field of its own acted
/// on.
const TARGET_FIELDS: &[&str] = &[
    "file_path",
    "notebook_path",
    "path",
    "command",
    "pattern",
    "url",
    "query",
    "description",
];

/// The tool a Claude Code tool name stands for, and the input fields that
/// may say what a call to it acted on, the first the input has winning.
/// Built-in tools are mapped by name, each with the one field it names its
/// target by when it has one; MCP tools (`mcp__<server>__<tool>`) and
/// anything else are [`ToolName::Other`]. A tool with no field of its own is
/// read for any of [`TARGET_FIELDS`].
fn tool(name: &str) -> (ToolName, &'static [&'static str]) {
    match name {
        "Read" => (ToolName::Read, &["file_path"]),
        "Write" => (ToolName::Write, &["file_path"]),
        "Edit" | "MultiEdit" => (ToolName::Edit, &["file_path"]),
        "NotebookEdit" => (ToolName::Edit, &["notebook_path"]),
        "Bash" => (ToolName::Command, &["command"]),
        "Glob" | "Grep" => (ToolName::Search, &["pattern"]),
        "LS" => (ToolName::Search, &["path"]),
        "WebFetch" | "web_fetch" => (ToolName::WebFetch, &["url"]),
        "WebSearch" | "web_search" => (ToolName::WebSearch, &["query"]),
        // `Task` is the name the Agent tool had before it was renamed.
        "Agent" | "Task" => (ToolName::Agent, &["description"]),
        "TodoWrite" | "TaskCreate" | "TaskUpdate" | "ExitPlanMode" => {
            (ToolName::Plan, TARGET_FIELDS)
        }
        _ => (ToolName::Other, TARGET_FIELDS),
    }
}

/// The tool a Claude Code tool name stands for (see [`tool`]).
pub(super) fn tool_name(name: &str) -> ToolName {
    tool(name).0
}

/// What a call to tool `name` with `input` acted on: the field each built-in
/// tool names it by, else the first of [`TARGET_FIELDS`] the input has.
pub(super) fn target<'a>(name: &str, input: &'a Value) -> Option<&'a str> {
    tool(name).1.iter().find_map(|field| str_at(input, field))
}

/// The files a call to tool `name` with `input` changes, as its input
/// describes them: an Edit's replaced lines, or every line a Write puts in a
/// file. The call's result, when read with it, refines them ([`refine`]).
pub(super) fn edits(name: &str, input: &Value) -> Vec<FileEdit> {
    let Some(path) = str_at(input, "file_path") else {
        return Vec::new();
    };
    let (change, hunks) = match name {
        "Edit" => (
            FileChange::Modified,
            vec![replacement(
                str_at(input, "old_string").unwrap_or_default(),
                str_at(input, "new_string").unwrap_or_default(),
            )],
        ),
        "MultiEdit" => (
            FileChange::Modified,
            input
                .get("edits")
                .and_then(Value::as_array)
                .map(|edits| {
                    edits
                        .iter()
                        .map(|edit| {
                            replacement(
                                str_at(edit, "old_string").unwrap_or_default(),
                                str_at(edit, "new_string").unwrap_or_default(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
        ),
        "Write" => (
            FileChange::Created,
            vec![DiffHunk {
                old_start: None,
                new_start: Some(1),
                lines: str_at(input, "content")
                    .unwrap_or_default()
                    .lines()
                    .map(|line| DiffLine::Added(line.to_owned()))
                    .collect(),
            }],
        ),
        _ => return Vec::new(),
    };
    vec![FileEdit {
        path: path.to_owned(),
        change,
        hunks,
    }]
}

/// The lines `old` replaced by `new`, with no line numbers.
fn replacement(old: &str, new: &str) -> DiffHunk {
    DiffHunk {
        old_start: None,
        new_start: None,
        lines: old
            .lines()
            .map(|line| DiffLine::Removed(line.to_owned()))
            .chain(new.lines().map(|line| DiffLine::Added(line.to_owned())))
            .collect(),
    }
}

/// Refines the edits a call's input described with its result: a failed call
/// changed nothing; a Write says whether it created or updated the file; and
/// a structured patch gives the hunks with their line numbers and context.
pub(super) fn refine(
    edits: &mut Vec<FileEdit>,
    failed: bool,
    kind: Option<&str>,
    patch: Option<&Value>,
) {
    if failed {
        edits.clear();
        return;
    }
    let [edit] = edits.as_mut_slice() else {
        return;
    };
    match kind {
        Some("create") => edit.change = FileChange::Created,
        Some("update") => edit.change = FileChange::Modified,
        _ => {}
    }
    let hunks = structured_patch(patch);
    if !hunks.is_empty() {
        edit.hunks = hunks;
    }
}

/// The hunks of a `structuredPatch`: `oldStart`, `newStart` and `lines`, each
/// line marked ` `, `-` or `+` as in a unified diff.
fn structured_patch(patch: Option<&Value>) -> Vec<DiffHunk> {
    let Some(hunks) = patch.and_then(Value::as_array) else {
        return Vec::new();
    };
    let start = |hunk: &Value, field: &str| {
        hunk.get(field)
            .and_then(Value::as_u64)
            .and_then(|line| u32::try_from(line).ok())
    };
    hunks
        .iter()
        .map(|hunk| DiffHunk {
            old_start: start(hunk, "oldStart"),
            new_start: start(hunk, "newStart"),
            lines: hunk
                .get("lines")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter_map(|line| match line.split_at_checked(1) {
                    Some(("+", text)) => Some(DiffLine::Added(text.to_owned())),
                    Some(("-", text)) => Some(DiffLine::Removed(text.to_owned())),
                    Some((" ", text)) => Some(DiffLine::Context(text.to_owned())),
                    // `\ No newline at end of file`, or an empty line.
                    _ => None,
                })
                .collect(),
        })
        .collect()
}

/// A tool result's `content` as text and images: a string, or an array of
/// `text` and `image` blocks.
pub(super) fn output(content: Value) -> (String, Vec<Image>) {
    match content {
        Value::Null => (String::new(), Vec::new()),
        Value::String(text) => (text, Vec::new()),
        Value::Array(blocks) => {
            let mut texts = Vec::new();
            let mut images = Vec::new();
            for block in blocks {
                if let Some(found) = image(&block) {
                    images.push(found);
                    continue;
                }
                match block {
                    Value::String(text) => texts.push(text),
                    Value::Object(mut block) => match block.remove("text") {
                        Some(Value::String(text)) => texts.push(text),
                        // A search result: its title and address.
                        _ => match block.get("url").and_then(Value::as_str) {
                            Some(url) => {
                                texts.push(match block.get("title").and_then(Value::as_str) {
                                    Some(title) => format!("{title} {url}"),
                                    None => url.to_owned(),
                                })
                            }
                            None => texts.push(Value::Object(block).to_string()),
                        },
                    },
                    other => texts.push(other.to_string()),
                }
            }
            (texts.join("\n"), images)
        }
        other => (other.to_string(), Vec::new()),
    }
}

/// An `image` block: base64 data held in the session, or an address that is
/// never fetched.
pub(super) fn image(block: &Value) -> Option<Image> {
    if str_at(block, "type") != Some("image") {
        return None;
    }
    let source = block.get("source")?;
    let field = |name: &str| str_at(source, name).map(str::to_owned);
    match str_at(source, "type") {
        Some("base64") => Some(Image::Inline {
            media_type: field("media_type")?,
            data: field("data")?,
        }),
        Some("url") => Some(Image::Remote { url: field("url")? }),
        _ => None,
    }
}

/// The wrapper Claude Code puts in a transcript in place of an output too
/// large for it, followed by where the output was stored and a preview.
const STORED_OUTPUT: &str = "<persisted-output>";

/// The folder in a session's folder that holds its stored tool outputs.
const TOOL_RESULTS: &str = "tool-results";

/// The full output a [`STORED_OUTPUT`] wrapper stands for, read from the
/// [`TOOL_RESULTS`] folder of the session folder `session`; `None` when
/// `text` is not a wrapper or the file cannot be read, so the wrapper is
/// kept.
///
/// The recorded path names the store the session was written in, which may
/// have moved since (D-45), so only its file name is used: the one in
/// `toolUseResult.persistedOutputPath`, else the one after "saved to:" in the
/// wrapper, else `<call id>.txt`.
pub(super) fn stored_output(
    text: &str,
    call_id: &str,
    recorded_path: Option<&str>,
    session: &Path,
) -> Option<String> {
    if !text.trim_start().starts_with(STORED_OUTPUT) {
        return None;
    }
    let file_name = |path: &str| {
        Path::new(path.trim())
            .file_name()
            .map(|name| name.to_owned())
    };
    let saved_to = text
        .lines()
        .find_map(|line| line.split_once("saved to:").map(|(_, path)| path));
    let name = recorded_path
        .and_then(file_name)
        .or_else(|| saved_to.and_then(file_name))
        .unwrap_or_else(|| format!("{call_id}.txt").into());
    let bytes = fs::read(session.join(TOOL_RESULTS).join(name)).ok()?;
    Some(match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn claude_tool_names_map_to_shared_names() {
        let names = [
            ("Read", ToolName::Read),
            ("Write", ToolName::Write),
            ("Edit", ToolName::Edit),
            ("MultiEdit", ToolName::Edit),
            ("Bash", ToolName::Command),
            ("Grep", ToolName::Search),
            ("Glob", ToolName::Search),
            ("WebFetch", ToolName::WebFetch),
            ("WebSearch", ToolName::WebSearch),
            ("Agent", ToolName::Agent),
            ("Task", ToolName::Agent),
            ("TodoWrite", ToolName::Plan),
            ("mcp__fixture_ci__fetch_build_log", ToolName::Other),
            ("Skill", ToolName::Other),
        ];
        for (name, expected) in names {
            assert_eq!(tool_name(name), expected, "{name}");
        }
    }

    #[test]
    fn claude_tool_targets_come_from_the_field_each_tool_acts_on() {
        let input = json!({ "command": "ls", "description": "List files" });
        assert_eq!(target("Bash", &input), Some("ls"));
        let input = json!({ "description": "Survey call sites", "prompt": "…" });
        assert_eq!(target("Agent", &input), Some("Survey call sites"));
        let input = json!({ "build": "nightly" });
        assert_eq!(target("mcp__ci__fetch", &input), None);
        let input = json!({ "url": "https://example.com/a" });
        assert_eq!(
            target("mcp__web__get", &input),
            Some("https://example.com/a")
        );
    }

    #[test]
    fn a_claude_edit_is_refined_by_its_structured_patch() {
        let input = json!({ "file_path": "/w/a.ts", "old_string": "a\nb", "new_string": "c" });
        let mut edits = edits("Edit", &input);
        assert_eq!(
            edits[0].hunks[0].lines,
            [
                DiffLine::Removed("a".into()),
                DiffLine::Removed("b".into()),
                DiffLine::Added("c".into()),
            ]
        );
        let patch = json!([{ "oldStart": 3, "newStart": 3, "lines": [" x", "-a", "-b", "+c", "\\ No newline at end of file"] }]);
        refine(&mut edits, false, None, Some(&patch));
        assert_eq!(edits[0].change, FileChange::Modified);
        assert_eq!(edits[0].hunks[0].old_start, Some(3));
        assert_eq!(
            edits[0].hunks[0].lines,
            [
                DiffLine::Context("x".into()),
                DiffLine::Removed("a".into()),
                DiffLine::Removed("b".into()),
                DiffLine::Added("c".into()),
            ]
        );

        refine(&mut edits, true, None, None);
        assert!(edits.is_empty(), "a failed edit changed no file");
    }

    #[test]
    fn a_claude_write_creates_or_updates_its_file() {
        let input = json!({ "file_path": "/w/new.md", "content": "# A\n\nb\n" });
        let mut created = edits("Write", &input);
        assert_eq!(created[0].change, FileChange::Created);
        assert_eq!(created[0].hunks[0].lines.len(), 3);
        refine(&mut created, false, Some("update"), Some(&json!([])));
        assert_eq!(created[0].change, FileChange::Modified);
        assert!(edits("Read", &json!({ "file_path": "/w/a" })).is_empty());
    }

    #[test]
    fn claude_tool_output_joins_text_blocks_and_keeps_images() {
        let (text, images) = output(json!([
            { "type": "text", "text": "one" },
            { "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBO" } },
            { "type": "text", "text": "two" },
        ]));
        assert_eq!(text, "one\ntwo");
        assert_eq!(
            images,
            [Image::Inline {
                media_type: "image/png".into(),
                data: "iVBO".into()
            }]
        );
        assert_eq!(output(json!("plain")).0, "plain");
        assert_eq!(output(Value::Null).0, "");
    }

    #[test]
    fn a_claude_stored_output_is_found_by_file_name_beside_the_transcript() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join(TOOL_RESULTS)).unwrap();
        fs::write(
            dir.path().join(TOOL_RESULTS).join("toolu_1.txt"),
            "full output",
        )
        .unwrap();
        let wrapper = "<persisted-output>\nOutput too large (1KB). Full output saved to: \
                       /elsewhere/.claude/projects/p/s/tool-results/toolu_1.txt\n\nPreview…";
        assert_eq!(
            stored_output(wrapper, "toolu_1", None, dir.path()).as_deref(),
            Some("full output")
        );
        assert_eq!(
            stored_output("<persisted-output>…", "toolu_1", None, dir.path()).as_deref(),
            Some("full output"),
            "the call id names the file when the wrapper does not"
        );
        assert_eq!(
            stored_output("plain output", "toolu_1", None, dir.path()),
            None
        );
        assert_eq!(
            stored_output(wrapper, "toolu_2", Some("/x/gone.txt"), dir.path()),
            None
        );
    }
}
