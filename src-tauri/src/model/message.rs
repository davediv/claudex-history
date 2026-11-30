//! Messages: the entries of a transcript, in one shape for every source.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::{Timestamp, ToolCall, ToolResult, Usage};

/// One entry in a transcript (§5.1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Message {
    /// Its place in recorded order within the session, counted from 0 with no
    /// gaps. Assigned when the session is read ([`read`](crate::reader::read)).
    pub order: u64,
    /// When it was recorded; `None` when its record carries no time.
    pub time: Option<Timestamp>,
    /// Who it came from.
    pub author: Author,
    /// For a context message, the sort of injected text it is, when known.
    pub context: Option<ContextKind>,
    /// What it is, with its content.
    pub kind: MessageKind,
    /// The tokens it accounts for, when its source recorded usage here. Usage
    /// repeated across the records of one reply is on one message only.
    pub usage: Option<Usage>,
    /// Part of a prompt attempt that was rewound and asked again (D-55).
    pub abandoned: bool,
}

impl Message {
    /// A message with no context label, no usage and not abandoned, numbered
    /// when its read is assembled.
    pub fn new(time: Option<Timestamp>, author: Author, kind: MessageKind) -> Self {
        Self {
            order: 0,
            time,
            author,
            context: None,
            kind,
            usage: None,
            abandoned: false,
        }
    }

    /// A record the reader could not read, kept as recorded (D-78): context,
    /// never the person's.
    pub fn unrecognised(
        time: Option<Timestamp>,
        reason: UnrecognisedReason,
        record_type: Option<String>,
        raw: String,
    ) -> Self {
        Self::new(
            time,
            Author::Context,
            MessageKind::Unrecognised(Unrecognised {
                reason,
                record_type,
                raw,
            }),
        )
    }

    /// Whether it is a line that was not a well-formed record (NFR-08).
    pub fn is_malformed(&self) -> bool {
        matches!(&self.kind, MessageKind::Unrecognised(record)
            if record.reason == UnrecognisedReason::Malformed)
    }
}

/// Who a message came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum Author {
    /// The person: only what they typed.
    Person,
    /// The agent: what it said, thought and did.
    Agent,
    /// Text the person did not type and the agent did not say — reminders,
    /// hook output, command wrappers, environment and developer messages —
    /// and markers and records the reader did not recognise. Never shown as
    /// the person's (D-77).
    Context,
}

/// The sort of injected text a context message is, for its label (D-77).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum ContextKind {
    /// A reminder the source added to a prompt.
    SystemReminder,
    /// Output from a hook the person configured.
    HookOutput,
    /// The wrapper around a slash command and its output.
    CommandWrapper,
    /// A description of the environment, such as the folder and shell.
    Environment,
    /// Instructions from the developer or the source itself.
    Developer,
    /// Any other injected text.
    Other,
}

/// What a message is, with its content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum MessageKind {
    /// Prose or Markdown, with any images sent alongside it.
    Text {
        /// The text, as recorded.
        text: String,
        /// Images that came with it.
        images: Vec<Image>,
    },
    /// The agent's reasoning.
    Thinking {
        /// The reasoning text.
        text: String,
    },
    /// An action the agent took, with its result once read.
    ToolCall(ToolCall),
    /// A result whose call this read did not include.
    ToolResult(ToolResult),
    /// A boundary in the session, such as a compaction or a turn.
    Marker(Marker),
    /// A record the reader could not read, kept as recorded (D-78).
    Unrecognised(Unrecognised),
}

impl MessageKind {
    /// The name its `type` field carries, such as `toolCall`.
    pub fn tag(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Thinking { .. } => "thinking",
            Self::ToolCall(_) => "toolCall",
            Self::ToolResult(_) => "toolResult",
            Self::Marker(_) => "marker",
            Self::Unrecognised(_) => "unrecognised",
        }
    }
}

/// An image in a message or a tool's output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Image {
    /// Image data held in the session.
    Inline {
        /// Its media type, such as `image/png`.
        media_type: String,
        /// The image, base64-encoded.
        data: String,
    },
    /// An image the session refers to by address. It is never fetched.
    Remote {
        /// Its address.
        url: String,
    },
}

/// A boundary in a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum MarkerKind {
    /// The conversation so far was compacted into a summary (D-77).
    Compaction,
    /// A turn began.
    TurnStarted,
    /// A turn finished.
    TurnCompleted,
    /// A turn was stopped before it finished.
    TurnAborted,
}

/// A boundary in a session, with what its source recorded about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    /// What sort of boundary it is.
    pub kind: MarkerKind,
    /// What came with it, such as a compaction's summary or why a turn was
    /// aborted.
    pub text: Option<String>,
}

/// A record the reader could not read, kept exactly as recorded so it can be
/// shown raw and read again by a later version (D-78, NFR-08).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub struct Unrecognised {
    /// Why the reader could not read it.
    pub reason: UnrecognisedReason,
    /// The type its source gave the record or content block, when the line
    /// parsed far enough to tell.
    pub record_type: Option<String>,
    /// The record, exactly as recorded.
    pub raw: String,
}

/// Why a reader could not read a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS), ts(export))]
#[serde(rename_all = "camelCase")]
pub enum UnrecognisedReason {
    /// The record parsed, but its type or shape is not one the reader knows.
    Unknown,
    /// The line is not a well-formed record.
    Malformed,
}

/// Moves each tool result into the call it answers when that call is among
/// `messages` and has no output yet, and drops the result's own message. A
/// result whose call is not there stays a [`MessageKind::ToolResult`]. Every
/// other message keeps its place.
pub fn pair_tool_results(messages: Vec<Message>) -> Vec<Message> {
    let mut paired: Vec<Message> = Vec::with_capacity(messages.len());
    // Call id → index in `paired` of a call still waiting for its result.
    let mut waiting: HashMap<String, usize> = HashMap::new();
    for message in messages {
        let message = match message.kind {
            MessageKind::ToolResult(result) => match waiting.remove(&result.call_id) {
                Some(index) => {
                    if let MessageKind::ToolCall(call) = &mut paired[index].kind {
                        call.output = Some(result.output);
                    }
                    continue;
                }
                None => Message {
                    kind: MessageKind::ToolResult(result),
                    ..message
                },
            },
            kind => Message { kind, ..message },
        };
        if let MessageKind::ToolCall(call) = &message.kind
            && call.output.is_none()
        {
            waiting.insert(call.call_id.clone(), paired.len());
        }
        paired.push(message);
    }
    paired
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ToolName, ToolOutput, ToolStatus};
    use crate::test_support::text;

    fn call(id: &str) -> Message {
        Message::new(
            None,
            Author::Agent,
            MessageKind::ToolCall(ToolCall::new(
                id,
                ToolName::Read,
                "Read",
                Some("src/main.rs"),
                serde_json::json!({ "file_path": "src/main.rs" }),
            )),
        )
    }

    fn result(id: &str, status: ToolStatus, text: &str) -> Message {
        Message::new(
            None,
            Author::Agent,
            MessageKind::ToolResult(ToolResult {
                call_id: id.into(),
                output: ToolOutput::text(status, text),
            }),
        )
    }

    fn call_output(message: &Message) -> Option<&ToolOutput> {
        match &message.kind {
            MessageKind::ToolCall(call) => call.output.as_ref(),
            other => panic!("expected a tool call, got {other:?}"),
        }
    }

    #[test]
    fn a_message_kind_tag_is_the_type_it_crosses_the_bridge_with() {
        let kinds = [
            MessageKind::Text {
                text: "hi".into(),
                images: Vec::new(),
            },
            MessageKind::Thinking { text: "hm".into() },
            MessageKind::ToolResult(ToolResult {
                call_id: "c1".into(),
                output: ToolOutput::text(ToolStatus::Succeeded, "ok"),
            }),
            MessageKind::Marker(Marker {
                kind: MarkerKind::Compaction,
                text: None,
            }),
            MessageKind::Unrecognised(Unrecognised {
                reason: UnrecognisedReason::Unknown,
                record_type: None,
                raw: "{}".into(),
            }),
        ];
        for kind in kinds {
            assert_eq!(serde_json::to_value(&kind).unwrap()["type"], kind.tag());
        }
    }

    #[test]
    fn results_pair_with_their_calls_in_recorded_order() {
        let paired = pair_tool_results(vec![
            text(Author::Person, "read both"),
            call("a"),
            call("b"),
            result("b", ToolStatus::Failed, "no such file"),
            result("a", ToolStatus::Succeeded, "fn main() {}"),
            text(Author::Agent, "done"),
        ]);
        assert_eq!(paired.len(), 4);
        assert_eq!(paired[0], text(Author::Person, "read both"));
        assert_eq!(
            call_output(&paired[1]),
            Some(&ToolOutput::text(ToolStatus::Succeeded, "fn main() {}"))
        );
        assert_eq!(
            call_output(&paired[2]),
            Some(&ToolOutput::text(ToolStatus::Failed, "no such file"))
        );
        assert_eq!(paired[3], text(Author::Agent, "done"));
    }

    #[test]
    fn a_result_without_its_call_stays_a_tool_result() {
        let orphan = result("earlier", ToolStatus::Succeeded, "ok");
        let paired = pair_tool_results(vec![orphan.clone(), call("a")]);
        assert_eq!(paired[0], orphan);
        assert_eq!(call_output(&paired[1]), None);
    }

    #[test]
    fn a_second_result_for_one_call_is_kept_apart() {
        let second = result("a", ToolStatus::Failed, "again");
        let paired = pair_tool_results(vec![
            call("a"),
            result("a", ToolStatus::Succeeded, "first"),
            second.clone(),
        ]);
        assert_eq!(paired.len(), 2);
        assert_eq!(
            call_output(&paired[0]),
            Some(&ToolOutput::text(ToolStatus::Succeeded, "first"))
        );
        assert_eq!(paired[1], second);
    }

    #[test]
    fn message_kinds_serialise_with_explicit_tags() {
        let time = crate::test_support::at("10:00:00");
        let mut context = Message::new(
            Some(time),
            Author::Context,
            MessageKind::Text {
                text: "<system-reminder>".into(),
                images: vec![Image::Remote {
                    url: "https://example.com/a.png".into(),
                }],
            },
        );
        context.context = Some(ContextKind::SystemReminder);
        context.order = 3;
        assert_eq!(
            serde_json::to_value(&context).unwrap(),
            serde_json::json!({
                "order": 3,
                "time": "2026-11-29T10:00:00Z",
                "author": "context",
                "context": "systemReminder",
                "kind": {
                    "type": "text",
                    "text": "<system-reminder>",
                    "images": [{ "type": "remote", "url": "https://example.com/a.png" }]
                },
                "usage": null,
                "abandoned": false
            })
        );

        let kinds = [
            (
                MessageKind::Thinking { text: "hmm".into() },
                serde_json::json!({ "type": "thinking", "text": "hmm" }),
            ),
            (
                MessageKind::ToolResult(ToolResult {
                    call_id: "c1".into(),
                    output: ToolOutput {
                        status: ToolStatus::Succeeded,
                        text: "ok".into(),
                        images: vec![Image::Inline {
                            media_type: "image/png".into(),
                            data: "iVBORw0K".into(),
                        }],
                    },
                }),
                serde_json::json!({
                    "type": "toolResult",
                    "callId": "c1",
                    "output": {
                        "status": "succeeded",
                        "text": "ok",
                        "images": [{ "type": "inline", "mediaType": "image/png", "data": "iVBORw0K" }]
                    }
                }),
            ),
            (
                MessageKind::Marker(Marker {
                    kind: MarkerKind::Compaction,
                    text: Some("summary".into()),
                }),
                serde_json::json!({ "type": "marker", "kind": "compaction", "text": "summary" }),
            ),
            (
                MessageKind::Unrecognised(Unrecognised {
                    reason: UnrecognisedReason::Unknown,
                    record_type: Some("future-record".into()),
                    raw: r#"{"type":"future-record"}"#.into(),
                }),
                serde_json::json!({
                    "type": "unrecognised",
                    "reason": "unknown",
                    "recordType": "future-record",
                    "raw": "{\"type\":\"future-record\"}"
                }),
            ),
        ];
        for (kind, expected) in kinds {
            let json = serde_json::to_value(&kind).unwrap();
            assert_eq!(json, expected);
            assert_eq!(serde_json::from_value::<MessageKind>(json).unwrap(), kind);
        }

        let call = call("c2");
        let json = serde_json::to_value(&call).unwrap();
        assert_eq!(json["kind"]["type"], "toolCall");
        assert_eq!(json["kind"]["name"], "read");
        assert_eq!(serde_json::from_value::<Message>(json).unwrap(), call);
        let back = serde_json::from_value::<Message>(serde_json::to_value(&context).unwrap());
        assert_eq!(back.unwrap(), context);
    }
}
