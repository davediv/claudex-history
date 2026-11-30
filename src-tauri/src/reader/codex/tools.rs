//! Codex's tool calls and their outputs, in the model's shape (D-13).
//!
//! A call is a `function_call` (its `arguments` a JSON string), a
//! `custom_tool_call` (its `input` free text, such as an `apply_patch`
//! patch), a `local_shell_call` from older CLIs, or a `web_search_call`. The
//! output arrives in a later `function_call_output` or
//! `custom_tool_call_output` naming the same `call_id`; [`read`] pairs them.
//!
//! [`read`]: crate::reader::read

use serde_json::{Map, Value};

use crate::model::{
    DiffHunk, DiffLine, FileChange, FileEdit, Image, ToolCall, ToolName, ToolOutput, ToolStatus,
};

/// The tool a `web_search_call` stands for, as Codex names it.
const WEB_SEARCH: &str = "web_search";

/// A `function_call`, its `arguments` kept parsed as the call's input.
pub(super) fn function_call(call_id: &str, name: &str, arguments: Option<&Value>) -> ToolCall {
    let input = match arguments {
        Some(Value::String(text)) => {
            serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.clone()))
        }
        Some(value) => value.clone(),
        None => Value::Null,
    };
    let text = |key: &str| str_at(&input, key).map(str::to_owned);
    let (tool, target) = match name {
        "exec_command" => (ToolName::Command, text("cmd")),
        "shell_command" => (ToolName::Command, text("command")),
        "shell" | "local_shell" | "container.exec" => {
            (ToolName::Command, command_line(input.get("command")))
        }
        "apply_patch" => {
            let patch = str_at(&input, "input")
                .or(input.as_str())
                .unwrap_or_default();
            return patch_call(call_id, name, patch, input.clone());
        }
        "update_plan" => (ToolName::Plan, text("explanation")),
        "view_image" => (ToolName::Read, text("path")),
        "read_file" => (ToolName::Read, text("file_path").or_else(|| text("path"))),
        "list_dir" => (ToolName::Search, text("dir_path").or_else(|| text("path"))),
        "grep_files" => (ToolName::Search, text("pattern")),
        "spawn_agent" => (
            ToolName::Agent,
            text("message").or_else(|| text("task_name")),
        ),
        _ => (ToolName::Other, None),
    };
    ToolCall::new(call_id, tool, name, target.as_deref(), input)
}

/// A `custom_tool_call`, whose `input` is free text kept as recorded. An
/// `apply_patch` call carries the files it changed (D-13).
pub(super) fn custom_call(call_id: &str, name: &str, input: &str) -> ToolCall {
    if name == "apply_patch" {
        return patch_call(call_id, name, input, Value::String(input.to_owned()));
    }
    ToolCall::new(
        call_id,
        ToolName::Other,
        name,
        None,
        Value::String(input.to_owned()),
    )
}

/// A `local_shell_call`, written by older CLIs: the command is in its
/// `action`.
pub(super) fn local_shell_call(call_id: &str, action: Option<&Value>) -> ToolCall {
    let action = action.cloned().unwrap_or(Value::Null);
    let target = command_line(action.get("command"));
    ToolCall::new(
        call_id,
        ToolName::Command,
        "local_shell",
        target.as_deref(),
        action,
    )
}

/// A `web_search_call`. Its record is the whole call: a search names its
/// query and an opened page its address, and the status says how it went.
pub(super) fn web_search_call(call_id: &str, item: &Map<String, Value>) -> ToolCall {
    let action = item.get("action").cloned().unwrap_or(Value::Null);
    let (tool, target) = match str_at(&action, "type") {
        Some("open_page" | "find_in_page") => (
            ToolName::WebFetch,
            str_at(&action, "url").map(str::to_owned),
        ),
        _ => (
            ToolName::WebSearch,
            str_at(&action, "query").map(str::to_owned).or_else(|| {
                let queries = action.get("queries")?.as_array()?;
                let queries: Vec<&str> = queries.iter().filter_map(Value::as_str).collect();
                Some(queries.join("; "))
            }),
        ),
    };
    let mut call = ToolCall::new(call_id, tool, WEB_SEARCH, target.as_deref(), action);
    call.output = match item.get("status").and_then(Value::as_str) {
        Some("completed") => Some(text_output(ToolStatus::Succeeded, String::new())),
        Some("failed") => Some(text_output(ToolStatus::Failed, String::new())),
        _ => None,
    };
    call
}

/// What a tool returned, from the `output` of a `function_call_output` or
/// `custom_tool_call_output`.
///
/// The output is text, or a JSON string with the text in `output` and the
/// exit code in `metadata` (custom tools and the older `shell` tool), or a
/// list of content items, or an object with `content` and `success`. A
/// command's exit code decides whether it succeeded.
pub(super) fn output(value: Option<&Value>) -> ToolOutput {
    match value {
        Some(Value::String(text)) => text_or_json_output(text),
        Some(Value::Array(items)) => content_output(items, ToolStatus::Succeeded),
        Some(Value::Object(object)) => {
            let status = match object.get("success").and_then(Value::as_bool) {
                Some(false) => ToolStatus::Failed,
                _ => ToolStatus::Succeeded,
            };
            match object.get("content") {
                Some(Value::String(text)) => text_output(status, text.clone()),
                Some(Value::Array(items)) => content_output(items, status),
                _ => text_output(status, Value::Object(object.clone()).to_string()),
            }
        }
        Some(Value::Null) | None => text_output(ToolStatus::Succeeded, String::new()),
        Some(other) => text_output(ToolStatus::Succeeded, other.to_string()),
    }
}

/// Each file a patch in Codex's `apply_patch` format changes (`*** Add
/// File:`, `*** Update File:` with an optional `*** Move to:`, `*** Delete
/// File:`), with its changed lines. Each `@@` starts a hunk; the format
/// carries no line numbers.
pub(super) fn patch_edits(patch: &str) -> Vec<FileEdit> {
    let mut edits = Vec::new();
    let mut edit: Option<FileEdit> = None;
    let mut hunk: Vec<DiffLine> = Vec::new();
    for line in patch.lines() {
        let started = [
            ("*** Add File: ", FileChange::Created),
            ("*** Update File: ", FileChange::Modified),
            ("*** Delete File: ", FileChange::Deleted),
        ]
        .into_iter()
        .find_map(|(prefix, change)| Some((line.strip_prefix(prefix)?, change)));
        if let Some((path, change)) = started {
            finish_hunk(&mut edit, &mut hunk);
            edits.extend(edit.take());
            edit = Some(FileEdit {
                path: path.trim().to_owned(),
                change,
                hunks: Vec::new(),
            });
            continue;
        }
        if let Some(to) = line.strip_prefix("*** Move to: ") {
            if let Some(edit) = &mut edit {
                edit.change = FileChange::Moved {
                    to: to.trim().to_owned(),
                };
            }
            continue;
        }
        // `*** Begin Patch`, `*** End Patch`, `*** End of File`.
        if line.starts_with("*** ") {
            continue;
        }
        if edit.is_none() {
            continue;
        }
        if line.starts_with("@@") {
            finish_hunk(&mut edit, &mut hunk);
            continue;
        }
        let diff = if let Some(added) = line.strip_prefix('+') {
            DiffLine::Added(added.to_owned())
        } else if let Some(removed) = line.strip_prefix('-') {
            DiffLine::Removed(removed.to_owned())
        } else {
            DiffLine::Context(line.strip_prefix(' ').unwrap_or(line).to_owned())
        };
        hunk.push(diff);
    }
    finish_hunk(&mut edit, &mut hunk);
    edits.extend(edit);
    edits
}

/// Moves the lines gathered so far into a hunk of `edit`, when there are any.
fn finish_hunk(edit: &mut Option<FileEdit>, hunk: &mut Vec<DiffLine>) {
    if let Some(edit) = edit
        && !hunk.is_empty()
    {
        edit.hunks.push(DiffHunk {
            old_start: None,
            new_start: None,
            lines: std::mem::take(hunk),
        });
    }
    hunk.clear();
}

/// An `apply_patch` call, with the files the patch changes; its target is
/// the first of them.
fn patch_call(call_id: &str, name: &str, patch: &str, input: Value) -> ToolCall {
    let edits = patch_edits(patch);
    let target = edits.first().map(|edit| edit.path.clone());
    let mut call = ToolCall::new(call_id, ToolName::Edit, name, target.as_deref(), input);
    call.edits = edits;
    call
}

/// A command given as a list of words: the script of `bash -lc <script>`,
/// else the words joined; a command given as text is kept.
fn command_line(command: Option<&Value>) -> Option<String> {
    match command? {
        Value::String(text) => Some(text.clone()),
        Value::Array(words) => {
            let words: Vec<&str> = words.iter().filter_map(Value::as_str).collect();
            match words.as_slice() {
                [_shell, "-lc" | "-c", script] => Some((*script).to_owned()),
                words => Some(words.join(" ")),
            }
        }
        _ => None,
    }
}

/// Output given as text: a JSON object with an `output` string and a
/// `metadata.exit_code`, or plain text whose header may name an exit code.
fn text_or_json_output(text: &str) -> ToolOutput {
    if text.trim_start().starts_with('{')
        && let Ok(Value::Object(object)) = serde_json::from_str::<Value>(text)
        && let Some(Value::String(inner)) = object.get("output")
    {
        let code = object
            .get("metadata")
            .and_then(|metadata| metadata.get("exit_code"))
            .and_then(Value::as_i64);
        return text_output(code.map_or(ToolStatus::Succeeded, status_of), inner.clone());
    }
    let status = header_exit_code(text).map_or(ToolStatus::Succeeded, status_of);
    text_output(status, text.to_owned())
}

/// The exit code a command's output names in its header, before `Output:`:
/// `Process exited with code N` (`exec_command`) or `Exit code: N`
/// (`shell_command`).
fn header_exit_code(text: &str) -> Option<i64> {
    for line in text.lines().take(8) {
        if line == "Output:" {
            break;
        }
        if let Some(code) = line
            .strip_prefix("Process exited with code ")
            .or_else(|| line.strip_prefix("Exit code: "))
        {
            return code.trim().parse().ok();
        }
    }
    None
}

fn status_of(exit_code: i64) -> ToolStatus {
    if exit_code == 0 {
        ToolStatus::Succeeded
    } else {
        ToolStatus::Failed
    }
}

/// Output given as content items: their text, joined, and their images.
fn content_output(items: &[Value], status: ToolStatus) -> ToolOutput {
    let mut texts = Vec::new();
    let mut images = Vec::new();
    for item in items {
        if let Some(text) = str_at(item, "text") {
            texts.push(text);
        } else if let Some(image) = image(item) {
            images.push(image);
        }
    }
    ToolOutput {
        status,
        text: texts.join("\n"),
        images,
    }
}

fn text_output(status: ToolStatus, text: String) -> ToolOutput {
    ToolOutput {
        status,
        text,
        images: Vec::new(),
    }
}

/// An `input_image` content item: a `data:` URL is held inline, any other
/// address is kept as a reference and never fetched.
pub(super) fn image(item: &Value) -> Option<Image> {
    let url = match item.get("image_url")? {
        Value::String(url) => url.as_str(),
        object => str_at(object, "url")?,
    };
    if let Some(data_url) = url.strip_prefix("data:")
        && let Some((media_type, data)) = data_url.split_once(";base64,")
    {
        return Some(Image::Inline {
            media_type: media_type.to_owned(),
            data: data.to_owned(),
        });
    }
    Some(Image::Remote {
        url: url.to_owned(),
    })
}

/// The string at `key` of `value`, when it is one.
pub(super) fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_codex_patch_becomes_file_edits_with_their_hunks() {
        let patch = "*** Begin Patch\n\
                     *** Update File: src/rank.ts\n\
                     *** Move to: src/ranking.ts\n\
                     @@ export function rank\n \
                     keep me\n\
                     -old line\n\
                     +new line\n\
                     @@\n\
                     +second hunk\n\
                     *** End of File\n\
                     *** Add File: src/new.ts\n\
                     +export const a = 1;\n\
                     *** Delete File: src/gone.ts\n\
                     *** End Patch\n";
        let edits = patch_edits(patch);
        assert_eq!(edits.len(), 3);

        assert_eq!(edits[0].path, "src/rank.ts");
        assert_eq!(
            edits[0].change,
            FileChange::Moved {
                to: "src/ranking.ts".into()
            }
        );
        assert_eq!(edits[0].hunks.len(), 2);
        assert_eq!(
            edits[0].hunks[0].lines,
            [
                DiffLine::Context("keep me".into()),
                DiffLine::Removed("old line".into()),
                DiffLine::Added("new line".into()),
            ]
        );
        assert_eq!(
            edits[0].hunks[1].lines,
            [DiffLine::Added("second hunk".into())]
        );

        assert_eq!(edits[1].path, "src/new.ts");
        assert_eq!(edits[1].change, FileChange::Created);
        assert_eq!(
            edits[1].hunks[0].lines,
            [DiffLine::Added("export const a = 1;".into())]
        );

        assert_eq!(edits[2].path, "src/gone.ts");
        assert_eq!(edits[2].change, FileChange::Deleted);
        assert!(edits[2].hunks.is_empty());
    }

    #[test]
    fn a_codex_apply_patch_call_is_an_edit_targeting_its_first_file() {
        let patch = "*** Begin Patch\n*** Update File: a.ts\n@@\n-x\n+y\n*** End Patch\n";
        let custom = custom_call("c1", "apply_patch", patch);
        assert_eq!(custom.name, ToolName::Edit);
        assert_eq!(custom.target.as_deref(), Some("a.ts"));
        assert_eq!(custom.input, Value::String(patch.into()));
        assert_eq!(custom.edits.len(), 1);

        let arguments = Value::String(json!({ "input": patch }).to_string());
        let function = function_call("c2", "apply_patch", Some(&arguments));
        assert_eq!(function.name, ToolName::Edit);
        assert_eq!(function.edits, custom.edits);
    }

    #[test]
    fn codex_commands_are_named_by_their_command_line() {
        let exec = Value::String(r#"{"cmd":"bun test","workdir":"/w"}"#.into());
        let call = function_call("c1", "exec_command", Some(&exec));
        assert_eq!(call.name, ToolName::Command);
        assert_eq!(call.target.as_deref(), Some("bun test"));
        assert_eq!(call.input["workdir"], "/w");

        let shell = Value::String(r#"{"command":["bash","-lc","wc -w notes.md"]}"#.into());
        let call = function_call("c2", "shell", Some(&shell));
        assert_eq!(call.target.as_deref(), Some("wc -w notes.md"));

        let local = local_shell_call("c3", Some(&json!({ "command": ["ls", "-la"] })));
        assert_eq!(local.name, ToolName::Command);
        assert_eq!(local.target.as_deref(), Some("ls -la"));

        let unparsed = Value::String("not json".into());
        let call = function_call("c4", "mystery", Some(&unparsed));
        assert_eq!(call.name, ToolName::Other);
        assert_eq!(call.input, Value::String("not json".into()));
    }

    #[test]
    fn codex_tool_output_status_follows_the_exit_code() {
        let exec = Value::String(
            "Chunk ID: 1\nWall time: 0.1 seconds\nProcess exited with code 2\nOutput:\nboom\n"
                .into(),
        );
        assert_eq!(output(Some(&exec)).status, ToolStatus::Failed);
        let shell = Value::String("Exit code: 0\nWall time: 2.1 seconds\nOutput:\nok\n".into());
        assert_eq!(output(Some(&shell)).status, ToolStatus::Succeeded);

        let json_output = Value::String(
            json!({ "output": "patch failed\n", "metadata": { "exit_code": 1 } }).to_string(),
        );
        let parsed = output(Some(&json_output));
        assert_eq!(parsed.status, ToolStatus::Failed);
        assert_eq!(parsed.text, "patch failed\n");

        let other_json = Value::String(r#"{"task_name":"/root/indexer"}"#.into());
        let kept = output(Some(&other_json));
        assert_eq!(kept.status, ToolStatus::Succeeded);
        assert_eq!(kept.text, r#"{"task_name":"/root/indexer"}"#);

        let object = json!({ "content": "denied", "success": false });
        assert_eq!(output(Some(&object)).status, ToolStatus::Failed);

        let items = json!([
            { "type": "input_text", "text": "a screenshot" },
            { "type": "input_image", "image_url": "data:image/png;base64,iVBORw0K" }
        ]);
        let parsed = output(Some(&items));
        assert_eq!(parsed.text, "a screenshot");
        assert_eq!(
            parsed.images,
            [Image::Inline {
                media_type: "image/png".into(),
                data: "iVBORw0K".into()
            }]
        );
    }

    #[test]
    fn a_codex_web_search_names_its_query_or_page() {
        let search = json!({
            "type": "web_search_call",
            "status": "completed",
            "action": { "type": "search", "query": "stable sort" }
        });
        let call = web_search_call("", search.as_object().unwrap());
        assert_eq!(call.name, ToolName::WebSearch);
        assert_eq!(call.target.as_deref(), Some("stable sort"));
        assert_eq!(
            call.output.map(|output| output.status),
            Some(ToolStatus::Succeeded)
        );

        let page = json!({
            "type": "web_search_call",
            "action": { "type": "open_page", "url": "https://example.com/a" }
        });
        let call = web_search_call("", page.as_object().unwrap());
        assert_eq!(call.name, ToolName::WebFetch);
        assert_eq!(call.target.as_deref(), Some("https://example.com/a"));
        assert_eq!(call.output, None);
    }
}
