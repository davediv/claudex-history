//! The shapes of Claude Code's records, as far as the reader relies on them
//! (fixtures/README.md, "Record reference").
//!
//! A line is read twice: once for the [`Envelope`] every record shares, which
//! skips everything else on the line without holding it, and then, for the
//! record types that carry a conversation, once more for that type's fields.
//! Plumbing such as `api-request-blob` is never read past its envelope, and a
//! tool result's structured copy (`toolUseResult`), which can repeat a
//! megabyte of output, is read only for the few fields the reader uses
//! (NFR-11).

use std::fmt;

use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

/// Record types that hold no conversation and are skipped by design (D-08,
/// D-78): every one seen on the author's machine. Any other type the reader
/// does not know is kept as unrecognised.
pub(super) const PLUMBING: &[&str] = &[
    "agent-name",
    "api-request",
    "api-request-blob",
    "api-request-shape",
    "atis-latch",
    "attachment",
    "bridge-session",
    "cost-state",
    "data-flow-records",
    "derived-from",
    "file-history-delta",
    "file-history-snapshot",
    "fork-context-ref",
    "last-prompt",
    "mode",
    "permission-mode",
    "queue-operation",
    "session-owner",
    "tools-used",
];

/// The model Claude Code names on replies it wrote itself, such as an API
/// error, rather than a model's.
pub(super) const SYNTHETIC_MODEL: &str = "<synthetic>";

/// The fields any record may carry.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Envelope {
    /// The record type.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// The record's id, for records in the conversation tree (D-08).
    pub uuid: Option<String>,
    /// The record before it in the tree.
    pub parent_uuid: Option<String>,
    /// On a compaction boundary, the record before the compaction.
    pub logical_parent_uuid: Option<String>,
    /// When it was written.
    pub timestamp: Option<String>,
    /// The working folder when it was written (D-45).
    pub cwd: Option<String>,
    /// The git branch when it was written.
    pub git_branch: Option<String>,
    /// What started the process that wrote it (D-74).
    pub entrypoint: Option<String>,
    /// The version of Claude Code that wrote it.
    pub version: Option<String>,
}

/// The two fields the start of a file is read for, when a read begins part
/// way through it: what started the session and its branch.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Head {
    pub entrypoint: Option<String>,
    pub git_branch: Option<String>,
}

/// A `user` record: a prompt, injected context, or tool results.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UserRecord {
    pub message: Option<UserMessage>,
    pub is_meta: Option<bool>,
    pub is_compact_summary: Option<bool>,
    /// `{"kind": "task-notification"}` on a background task's report.
    pub origin: Option<Value>,
    pub tool_use_result: Option<ToolUseResult>,
}

#[derive(Debug, Deserialize)]
pub(super) struct UserMessage {
    /// A string, or an array of `text`, `image` and `tool_result` blocks.
    #[serde(default)]
    pub content: Value,
}

/// An `assistant` record: one block of one reply.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AssistantRecord {
    pub message: Option<AssistantMessage>,
    /// The block's place in its reply: 0 for the first.
    pub api_block_index: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(super) struct AssistantMessage {
    /// The reply's id, shared by every record of the reply.
    pub id: Option<String>,
    pub model: Option<String>,
    /// An array of `text`, `thinking` and `tool_use` blocks.
    #[serde(default)]
    pub content: Value,
    pub usage: Option<Value>,
}

/// A `system` record; its `subtype` decides what it is.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SystemRecord {
    pub subtype: Option<String>,
    pub has_output: Option<bool>,
    pub hook_additional_context: Option<Value>,
    pub hook_errors: Option<Value>,
    pub stop_reason: Option<String>,
    pub hook_infos: Option<Value>,
}

/// A `custom-title` record: a title the person gave the session (D-09).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct CustomTitle {
    pub custom_title: Option<String>,
}

/// An `ai-title` record: a title Claude Code generated (D-09).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AiTitle {
    pub ai_title: Option<String>,
}

/// A subagent's metadata file, `agent-<id>.meta.json` (D-06).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SubagentMeta {
    pub agent_type: Option<String>,
    pub description: Option<String>,
    /// The `id` of the `Agent` tool call in the parent that started it.
    pub tool_use_id: Option<String>,
}

/// What the reader takes from a tool result's `toolUseResult`. It is an
/// object for most tools, an array for MCP tools and a string for some
/// failures; only an object's named fields are read, and the rest of it is
/// skipped without being held.
#[derive(Debug, Default)]
pub(super) struct ToolUseResult {
    /// `create` or `update`, for a Write.
    pub kind: Option<String>,
    /// For an Edit or a Write that changed a file, the hunks of the change.
    pub structured_patch: Option<Value>,
    /// For an output too large for the transcript, where it was stored.
    pub persisted_output_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToolUseResultFields {
    #[serde(rename = "type")]
    kind: Option<Value>,
    structured_patch: Option<Value>,
    persisted_output_path: Option<Value>,
}

impl<'de> Deserialize<'de> for ToolUseResult {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ToolUseResultVisitor)
    }
}

struct ToolUseResultVisitor;

impl<'de> Visitor<'de> for ToolUseResultVisitor {
    type Value = ToolUseResult;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a tool's structured result")
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<ToolUseResult, A::Error> {
        let fields = ToolUseResultFields::deserialize(MapAccessDeserializer::new(map))?;
        let string = |value: Option<Value>| match value {
            Some(Value::String(text)) => Some(text),
            _ => None,
        };
        Ok(ToolUseResult {
            kind: string(fields.kind),
            structured_patch: fields.structured_patch,
            persisted_output_path: string(fields.persisted_output_path),
        })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<ToolUseResult, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(ToolUseResult::default())
    }

    fn visit_str<E>(self, _: &str) -> Result<ToolUseResult, E> {
        Ok(ToolUseResult::default())
    }

    fn visit_bool<E>(self, _: bool) -> Result<ToolUseResult, E> {
        Ok(ToolUseResult::default())
    }

    fn visit_i64<E>(self, _: i64) -> Result<ToolUseResult, E> {
        Ok(ToolUseResult::default())
    }

    fn visit_u64<E>(self, _: u64) -> Result<ToolUseResult, E> {
        Ok(ToolUseResult::default())
    }

    fn visit_f64<E>(self, _: f64) -> Result<ToolUseResult, E> {
        Ok(ToolUseResult::default())
    }

    fn visit_unit<E>(self) -> Result<ToolUseResult, E> {
        Ok(ToolUseResult::default())
    }
}
