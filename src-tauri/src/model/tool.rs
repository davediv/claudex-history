//! Tool calls: the actions an agent took, in one shape for every source.

use serde::{Deserialize, Serialize};

use super::{Image, non_blank_line};

/// The longest target a tool call keeps, in characters, ellipsis included.
pub const TARGET_MAX_CHARS: usize = 200;

/// What a tool does, named the same whichever source recorded the call, so a
/// chip reads alike across sources.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum ToolName {
    /// Reads a file.
    Read,
    /// Creates a file, or replaces its whole content.
    Write,
    /// Changes part of one or more files.
    Edit,
    /// Runs a shell command.
    Command,
    /// Finds files by name, or text inside files.
    Search,
    /// Fetches a web page.
    WebFetch,
    /// Searches the web.
    WebSearch,
    /// Starts a subagent.
    Agent,
    /// Updates the agent's plan or to-do list.
    Plan,
    /// Anything else; the call's `source_name` says what.
    Other,
}

/// One action an agent took, with its result once the reader has seen it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    /// The source's id for the call, which its result and any subagent it
    /// started refer to.
    pub call_id: String,
    /// What the tool does, named the same across sources.
    pub name: ToolName,
    /// The tool's name as the source recorded it, such as `Bash` or
    /// `exec_command`.
    pub source_name: String,
    /// What the call acted on, on one line: a path, a command, a pattern, an
    /// address or a query.
    pub target: Option<String>,
    /// For a command call, the command it ran in full, as the source
    /// recorded it; `None` for any other call. Content stored before it was
    /// kept reads back without it.
    #[serde(default)]
    pub command: Option<String>,
    /// The call's input, as recorded.
    pub input: serde_json::Value,
    /// The call's result; `None` until the reader has seen it.
    pub output: Option<ToolOutput>,
    /// Each file the call changed, with enough to render a diff; empty for a
    /// call that changed no file.
    pub edits: Vec<FileEdit>,
}

impl ToolCall {
    /// A call with no output or edits yet. The target is put on one line and
    /// shortened to [`TARGET_MAX_CHARS`]; a blank one becomes `None`. A
    /// command call's target is its command, which is also kept in full.
    pub fn new(
        call_id: impl Into<String>,
        name: ToolName,
        source_name: impl Into<String>,
        target: Option<&str>,
        input: serde_json::Value,
    ) -> Self {
        Self {
            call_id: call_id.into(),
            name,
            source_name: source_name.into(),
            target: non_blank_line(target, TARGET_MAX_CHARS),
            command: target
                .filter(|command| name == ToolName::Command && !command.trim().is_empty())
                .map(str::to_owned),
            input,
            output: None,
            edits: Vec::new(),
        }
    }
}

/// What a tool returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ToolOutput {
    /// Whether the call succeeded.
    pub status: ToolStatus,
    /// The output as text, in full.
    pub text: String,
    /// Images the tool returned.
    pub images: Vec<Image>,
}

impl ToolOutput {
    /// An output of text alone.
    pub fn text(status: ToolStatus, text: impl Into<String>) -> Self {
        Self {
            status,
            text: text.into(),
            images: Vec::new(),
        }
    }
}

/// Whether a tool call succeeded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum ToolStatus {
    /// The call did what was asked.
    Succeeded,
    /// The call failed, was refused or was interrupted.
    Failed,
}

/// A tool result read without its call: the call was in an earlier read of a
/// growing file, or is missing. It names the call by id, so whoever holds
/// that call can attach it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct ToolResult {
    /// The id of the call it answers.
    pub call_id: String,
    /// What the tool returned.
    pub output: ToolOutput,
}

/// One file a tool call changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct FileEdit {
    /// The file's path, as recorded.
    pub path: String,
    /// How the file changed.
    pub change: FileChange,
    /// The changed lines, in file order. A file created or replaced whole has
    /// every line added; a deleted file may have none.
    pub hunks: Vec<DiffHunk>,
}

/// How a file changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum FileChange {
    /// The file was created.
    Created,
    /// The file's content changed.
    Modified,
    /// The file was deleted.
    Deleted,
    /// The file was moved, and its content may also have changed.
    Moved {
        /// The path it moved to.
        to: String,
    },
}

/// A run of changed lines, with any context around them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    /// The first line's number in the file before the change, when known.
    pub old_start: Option<u32>,
    /// The first line's number in the file after the change, when known.
    pub new_start: Option<u32>,
    /// The lines, in order.
    pub lines: Vec<DiffLine>,
}

/// One line of a diff.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(tag = "op", content = "text", rename_all = "camelCase")]
pub enum DiffLine {
    /// A line the change kept.
    Context(String),
    /// A line the change added.
    Added(String),
    /// A line the change removed.
    Removed(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_call_keeps_its_command_in_full_and_reads_back_without_it() {
        let script = format!("cd /work &&\n{}", "bun test ".repeat(40));
        let call = ToolCall::new(
            "c1",
            ToolName::Command,
            "Bash",
            Some(&script),
            serde_json::json!({ "command": script }),
        );
        assert_eq!(call.command.as_deref(), Some(script.as_str()));
        assert!(call.target.unwrap().chars().count() <= TARGET_MAX_CHARS);
        let read = ToolCall::new(
            "c2",
            ToolName::Read,
            "Read",
            Some("a.rs"),
            serde_json::json!({}),
        );
        assert_eq!(read.command, None);

        let mut stored = serde_json::to_value(&read).unwrap();
        stored.as_object_mut().unwrap().remove("command");
        assert_eq!(serde_json::from_value::<ToolCall>(stored).unwrap(), read);
    }

    #[test]
    fn a_tool_call_target_is_put_on_one_line() {
        let call = ToolCall::new(
            "call-1",
            ToolName::Command,
            "Bash",
            Some("cat <<EOF\nhello\nEOF"),
            serde_json::json!({ "command": "cat <<EOF\nhello\nEOF" }),
        );
        assert_eq!(call.target.as_deref(), Some("cat <<EOF hello EOF"));
        assert_eq!(call.output, None);
        assert!(call.edits.is_empty());

        let long = "x".repeat(TARGET_MAX_CHARS * 2);
        let call = ToolCall::new(
            "c",
            ToolName::Read,
            "Read",
            Some(&long),
            serde_json::json!({}),
        );
        assert_eq!(call.target.unwrap().chars().count(), TARGET_MAX_CHARS);
    }

    #[test]
    fn a_blank_target_is_none() {
        let call = ToolCall::new(
            "c",
            ToolName::Plan,
            "TodoWrite",
            Some(" \n "),
            serde_json::json!({}),
        );
        assert_eq!(call.target, None);
    }

    #[test]
    fn a_file_edit_serialises_with_what_a_diff_needs() {
        let mut call = ToolCall::new(
            "call-2",
            ToolName::Edit,
            "apply_patch",
            Some("src/old.ts"),
            serde_json::json!("*** Begin Patch"),
        );
        call.edits.push(FileEdit {
            path: "src/old.ts".into(),
            change: FileChange::Moved {
                to: "src/new.ts".into(),
            },
            hunks: vec![DiffHunk {
                old_start: Some(3),
                new_start: Some(3),
                lines: vec![
                    DiffLine::Context("import a".into()),
                    DiffLine::Removed("let x = 1".into()),
                    DiffLine::Added("let x = 2".into()),
                ],
            }],
        });
        call.output = Some(ToolOutput::text(ToolStatus::Failed, "patch did not apply"));

        let json = serde_json::to_value(&call).unwrap();
        assert_eq!(
            json,
            serde_json::json!({
                "callId": "call-2",
                "name": "edit",
                "sourceName": "apply_patch",
                "target": "src/old.ts",
                "command": null,
                "input": "*** Begin Patch",
                "output": { "status": "failed", "text": "patch did not apply", "images": [] },
                "edits": [{
                    "path": "src/old.ts",
                    "change": { "type": "moved", "to": "src/new.ts" },
                    "hunks": [{
                        "oldStart": 3,
                        "newStart": 3,
                        "lines": [
                            { "op": "context", "text": "import a" },
                            { "op": "removed", "text": "let x = 1" },
                            { "op": "added", "text": "let x = 2" }
                        ]
                    }]
                }]
            })
        );
        assert_eq!(serde_json::from_value::<ToolCall>(json).unwrap(), call);
    }
}
