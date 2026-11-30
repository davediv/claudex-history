//! Tests for the Claude Code reader, against the synthetic fixture store
//! (fixtures/README.md, read in place and never written) and sessions
//! written to temporary folders.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::translate::context_kind;
use super::*;
use crate::model::{
    Author, ContextKind, DiffLine, FileChange, Image, Marker, MarkerKind, Message, MessageKind,
    Session, Timestamp, TokenCounts, ToolName, ToolStatus, UnrecognisedReason,
};
use crate::reader::{Position, ReadReport, SessionRead, read};
use crate::test_support::{
    GENERATED_FOLDER, GeneratedSession, MemoryUse, measure_memory, write_claude_session,
};

const MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
const CONTEXT: &str = "c1a0de00-0000-4000-8000-000000000002";
const REWIND: &str = "c1a0de00-0000-4000-8000-000000000003";
const MULTIFOLDER: &str = "c1a0de00-0000-4000-8000-000000000004";
const PRINT: &str = "c1a0de00-0000-4000-8000-000000000006";
const ROBUST: &str = "c1a0de00-0000-4000-8000-000000000007";
const LARGE: &str = "c1a0de00-0000-4000-8000-000000000008";
const AGENT_1: &str = "ac0ffee0000000001";
const AGENT_2: &str = "ac0ffee0000000002";

const MB: usize = 1024 * 1024;

/// The fixture Claude Code store.
fn store() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/claude")
}

/// The figures the fixture README gives for each Claude Code session.
fn figures() -> Vec<Value> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/expected.json");
    let expected: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    expected["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|session| session["source"] == "claudeCode")
        .cloned()
        .collect()
}

fn listed(folder: &Path) -> Vec<SessionFile> {
    ClaudeReader.list(folder).unwrap()
}

fn fixture(id: &str) -> SessionFile {
    listed(&store())
        .into_iter()
        .find(|file| file.id == id)
        .unwrap_or_else(|| panic!("{id} is listed"))
}

fn read_whole(file: &SessionFile) -> SessionRead {
    read(&ClaudeReader, file, Position::START).unwrap()
}

fn text_of(message: &Message) -> &str {
    match &message.kind {
        MessageKind::Text { text, .. } | MessageKind::Thinking { text } => text,
        MessageKind::Marker(Marker { text, .. }) => text.as_deref().unwrap_or_default(),
        MessageKind::ToolCall(call) => call.target.as_deref().unwrap_or_default(),
        MessageKind::ToolResult(result) => &result.output.text,
        MessageKind::Unrecognised(record) => &record.raw,
    }
}

fn is_malformed(message: &Message) -> bool {
    matches!(&message.kind, MessageKind::Unrecognised(record) if record.reason == UnrecognisedReason::Malformed)
}

/// The kind's tag, as the fixture figures name it.
fn kind_tag(message: &Message) -> &'static str {
    match message.kind {
        MessageKind::Text { .. } => "text",
        MessageKind::Thinking { .. } => "thinking",
        MessageKind::ToolCall(_) => "toolCall",
        MessageKind::ToolResult(_) => "toolResult",
        MessageKind::Marker(_) => "marker",
        MessageKind::Unrecognised(_) => "unrecognised",
    }
}

fn author_tag(author: Author) -> &'static str {
    match author {
        Author::Person => "person",
        Author::Agent => "agent",
        Author::Context => "context",
    }
}

/// A session's usage per model, by the figures' names.
fn tokens_by_model(session: &Session) -> BTreeMap<String, Value> {
    session
        .usage
        .iter()
        .map(|usage| {
            let TokenCounts {
                input,
                cache_read,
                cache_write,
                output,
                reasoning,
            } = usage.tokens;
            (
                usage.model.clone().unwrap_or_default(),
                json!({
                    "input": input,
                    "cacheRead": cache_read,
                    "cacheWrite": cache_write,
                    "output": output,
                    "reasoning": reasoning,
                    "total": input + cache_read + cache_write + output,
                }),
            )
        })
        .collect()
}

/// A Claude Code project folder in a temporary store.
fn project(store: &Path) -> PathBuf {
    let project = store
        .join("projects")
        .join("-tmp-claudex-fixtures-scratch-notes");
    fs::create_dir_all(&project).unwrap();
    project
}

/// Writes `records`, one per line, as session `id` in a temporary store and
/// returns it as listed.
fn transcript(store: &Path, id: &str, records: &[Value]) -> SessionFile {
    let path = project(store).join(format!("{id}.jsonl"));
    let mut contents = String::new();
    for record in records {
        contents.push_str(&record.to_string());
        contents.push('\n');
    }
    fs::write(&path, contents).unwrap();
    listed(store)
        .into_iter()
        .find(|file| file.path == path)
        .unwrap()
}

/// A conversation record with the fields every one carries.
fn record(kind: &str, uuid: &str, parent: Option<&str>, fields: Value) -> Value {
    let mut record = json!({
        "parentUuid": parent,
        "cwd": "/tmp/claudex-fixtures/scratch-notes",
        "sessionId": "c1a0de00-0000-4000-8000-0000000000a1",
        "version": "2.1.332",
        "gitBranch": "main",
        "entrypoint": "cli",
        "type": kind,
        "uuid": uuid,
        "timestamp": "2026-11-20T10:00:00.000Z",
    });
    record
        .as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    record
}

fn assistant(uuid: &str, parent: &str, reply: &str, block: Value) -> Value {
    record(
        "assistant",
        uuid,
        Some(parent),
        json!({ "message": { "id": reply, "role": "assistant", "model": "claude-opus-4-5-20251101", "content": [block], "usage": { "input_tokens": 1, "output_tokens": 2 } } }),
    )
}

fn tool_result(uuid: &str, parent: &str, call: &str, text: &str) -> Value {
    record(
        "user",
        uuid,
        Some(parent),
        json!({ "message": { "role": "user", "content": [{ "type": "tool_result", "tool_use_id": call, "content": text }] } }),
    )
}

/// Copies `from` into `to`, recursively.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Every file under `folder` with its size, modified time and content hash.
fn snapshot(folder: &Path) -> BTreeMap<PathBuf, (u64, SystemTime, u64)> {
    let mut files = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let metadata = fs::metadata(&path).unwrap();
                let mut hasher = DefaultHasher::new();
                fs::read(&path).unwrap().hash(&mut hasher);
                files.insert(
                    path,
                    (
                        metadata.len(),
                        metadata.modified().unwrap(),
                        hasher.finish(),
                    ),
                );
            }
        }
    }
    files
}

#[test]
fn every_claude_fixture_session_reads_to_its_expected_figures() {
    let figures = figures();
    assert_eq!(figures.len(), 11);
    for figure in &figures {
        let key = figure["key"].as_str().unwrap();
        let file = fixture(figure["id"].as_str().unwrap());
        let read = read_whole(&file);
        let session = &read.session;

        assert_eq!(
            serde_json::to_value(session.kind).unwrap(),
            figure["kind"],
            "{key} kind"
        );
        assert_eq!(
            session.title().as_deref(),
            figure["title"].as_str(),
            "{key} title"
        );
        assert_eq!(
            session.folder.as_deref(),
            figure["startFolder"].as_str(),
            "{key} starting folder"
        );
        assert_eq!(json!(session.folders), figure["folders"], "{key} folders");
        assert_eq!(
            session.branch.as_deref(),
            figure["branch"].as_str(),
            "{key} branch"
        );
        let link = session.subagent.as_ref();
        assert_eq!(
            link.map(|link| link.parent_id.as_str()),
            figure["parent"].as_str(),
            "{key} parent"
        );
        assert_eq!(
            link.and_then(|link| link.spawned_by.as_deref()),
            figure["spawnedBy"].as_str(),
            "{key} spawning call"
        );
        assert_eq!(
            link.map(|link| format!(
                "{}: {}",
                link.agent_type.as_deref().unwrap_or_default(),
                link.description.as_deref().unwrap_or_default()
            ))
            .as_deref(),
            figure["label"].as_str(),
            "{key} label"
        );

        // The figures count messages without malformed lines, which the
        // reader keeps as unrecognised messages so they can be counted.
        let messages: Vec<&Message> = read.messages.iter().filter(|m| !is_malformed(m)).collect();
        let expected = &figure["messages"];
        assert_eq!(
            messages.len() as u64,
            figure["messageCount"],
            "{key} message count"
        );
        for tag in ["person", "agent", "context"] {
            let count = messages
                .iter()
                .filter(|m| author_tag(m.author) == tag)
                .count();
            assert_eq!(json!(count), expected[tag], "{key} {tag} messages");
        }
        for tag in ["text", "thinking", "toolCall", "marker", "unrecognised"] {
            let count = messages.iter().filter(|m| kind_tag(m) == tag).count();
            assert_eq!(json!(count), expected[tag], "{key} {tag} messages");
        }
        let abandoned = messages.iter().filter(|m| m.abandoned).count();
        assert_eq!(json!(abandoned), expected["abandoned"], "{key} abandoned");
        let paired = messages
            .iter()
            .filter(|m| matches!(&m.kind, MessageKind::ToolCall(call) if call.output.is_some()))
            .count();
        assert_eq!(
            json!(paired),
            figure["pairedToolResults"],
            "{key} paired results"
        );
        assert_eq!(
            read.report,
            ReadReport {
                unrecognised: expected["unrecognised"].as_u64().unwrap(),
                malformed: figure["malformedLines"].as_u64().unwrap(),
            },
            "{key} report"
        );

        assert_eq!(
            json!(tokens_by_model(session)),
            figure["tokensByModel"],
            "{key} tokens"
        );
        let models: Vec<String> = figure["tokensByModel"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(session.models, models, "{key} models");
        let with_usage = read.messages.iter().filter(|m| m.usage.is_some()).count();
        assert_eq!(
            json!(with_usage),
            figure["rawUsage"]["replies"],
            "{key} usage once per reply"
        );

        let unfinished = figure["unfinishedLastLine"].as_bool().unwrap();
        assert_eq!(
            read.position.offset < file.size,
            unfinished,
            "{key} unfinished last line"
        );
        assert_eq!(read.position.next_order, read.messages.len() as u64);
    }
}

#[test]
fn the_claude_fixture_store_lists_each_session_once_with_its_kind() {
    let files = listed(&store());
    let ids: HashSet<&str> = files.iter().map(|file| file.id.as_str()).collect();
    let figures = figures();
    let expected: HashSet<&str> = figures
        .iter()
        .map(|figure| figure["id"].as_str().unwrap())
        .collect();
    assert_eq!(files.len(), 11);
    assert_eq!(ids, expected);
    assert!(
        files
            .iter()
            .all(|file| file.source == SOURCE && !file.compressed)
    );
    let main = fixture(MAIN);
    assert_eq!(main.size, fs::metadata(&main.path).unwrap().len());
    assert_eq!(
        Timestamp::from(fs::metadata(&main.path).unwrap().modified().unwrap()),
        main.modified
    );

    let mut kinds = BTreeMap::new();
    for file in &files {
        *kinds
            .entry(
                serde_json::to_value(read_whole(file).session.kind)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned(),
            )
            .or_insert(0) += 1;
    }
    let expected: Value =
        serde_json::from_slice(&fs::read(store().join("../expected.json")).unwrap()).unwrap();
    let counts = &expected["sessionCounts"]["claudeCode"];
    for kind in ["mine", "headless", "subagent"] {
        assert_eq!(
            json!(kinds.get(kind).copied().unwrap_or(0)),
            counts[kind],
            "{kind}"
        );
    }
    assert_eq!(ClaudeReader.source().id(), "claudeCode");
    assert_eq!(ClaudeReader.name(), "Claude Code");
}

#[test]
fn a_claude_session_reads_prompts_replies_thinking_tools_and_images_in_recorded_order() {
    let read = read_whole(&fixture(MAIN));
    let shape: Vec<(&str, &str)> = read
        .messages
        .iter()
        .map(|m| (author_tag(m.author), kind_tag(m)))
        .collect();
    assert_eq!(
        shape,
        [
            ("person", "text"),
            ("agent", "thinking"),
            ("agent", "text"),
            ("agent", "toolCall"),
            ("agent", "toolCall"),
            ("agent", "toolCall"),
            ("agent", "toolCall"),
            ("agent", "toolCall"),
            ("agent", "thinking"),
            ("agent", "toolCall"),
            ("agent", "toolCall"),
            ("context", "text"),
            ("agent", "text"),
            ("person", "text"),
            ("agent", "text"),
        ]
    );
    let orders: Vec<u64> = read.messages.iter().map(|m| m.order).collect();
    assert_eq!(orders, (0..15).collect::<Vec<u64>>());
    let times: Vec<Timestamp> = read.messages.iter().map(|m| m.time.unwrap()).collect();
    assert!(
        times.windows(2).all(|pair| pair[0] <= pair[1]),
        "recorded order"
    );

    let MessageKind::Text { text, images } = &read.messages[0].kind else {
        panic!("the first prompt is text");
    };
    assert!(text.starts_with("Search results rank stale notes"));
    assert!(text.contains("cobalt heron migration"));
    assert!(
        matches!(&images[..], [Image::Inline { media_type, data }] if media_type == "image/png" && data.starts_with("iVBORw0K"))
    );
    assert!(text_of(&read.messages[1]).contains("saffronglacier"));
    assert_eq!(
        read.messages[11].context,
        Some(ContextKind::Other),
        "a task notification"
    );

    let calls: Vec<_> = read
        .messages
        .iter()
        .filter_map(|m| match &m.kind {
            MessageKind::ToolCall(call) => Some(call),
            _ => None,
        })
        .collect();
    let names: Vec<(ToolName, &str)> = calls
        .iter()
        .map(|c| (c.name, c.source_name.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            (ToolName::Read, "Read"),
            (ToolName::Command, "Bash"),
            (ToolName::Search, "Grep"),
            (ToolName::Edit, "Edit"),
            (ToolName::Command, "Bash"),
            (ToolName::Agent, "Agent"),
            (ToolName::Agent, "Agent"),
        ]
    );
    assert_eq!(
        calls[0].target.as_deref(),
        Some("/tmp/claudex-fixtures/quartz-app/src/search/rank.ts")
    );
    assert!(
        calls[0]
            .output
            .as_ref()
            .unwrap()
            .text
            .contains("export function rank")
    );
    assert!(
        calls[1].input["command"]
            .as_str()
            .unwrap()
            .contains("marzipanpylon")
    );
    let bash = calls[1].output.as_ref().unwrap();
    assert_eq!(bash.status, ToolStatus::Succeeded);
    assert!(bash.text.contains("obsidianwombat"));
    assert!(
        calls[5]
            .output
            .as_ref()
            .unwrap()
            .text
            .contains("tamarindbeacon")
    );
    assert_eq!(
        calls[5].target.as_deref(),
        Some("Survey ranking call sites")
    );

    // One usage per reply, on the reply's first message (D-106).
    assert!(read.messages[1].usage.is_some());
    assert!(read.messages[2].usage.is_none() && read.messages[3].usage.is_none());
}

#[test]
fn a_claude_edit_call_carries_its_structured_patch_and_a_write_creates_its_file() {
    let read = read_whole(&fixture(MAIN));
    let edit = read
        .messages
        .iter()
        .find_map(|m| match &m.kind {
            MessageKind::ToolCall(call) if call.source_name == "Edit" => Some(call),
            _ => None,
        })
        .unwrap();
    let [file_edit] = &edit.edits[..] else {
        panic!("one file edited");
    };
    assert_eq!(
        file_edit.path,
        "/tmp/claudex-fixtures/quartz-app/src/search/rank.ts"
    );
    assert_eq!(file_edit.change, FileChange::Modified);
    let [hunk] = &file_edit.hunks[..] else {
        panic!("one hunk");
    };
    assert_eq!((hunk.old_start, hunk.new_start), (Some(1), Some(1)));
    assert_eq!(
        hunk.lines,
        [
            DiffLine::Context("export function rank(notes: Note[]): Note[] {".into()),
            DiffLine::Removed("  return [...notes].sort((a, b) => b.score - a.score);".into()),
            DiffLine::Added("  return [...notes].sort(".into()),
            DiffLine::Added("    (a, b) => b.score - a.score || b.updatedAt - a.updatedAt,".into()),
            DiffLine::Added("  );".into()),
            DiffLine::Context("}".into()),
        ]
    );

    let read = read_whole(&fixture(CONTEXT));
    let write = read
        .messages
        .iter()
        .find_map(|m| match &m.kind {
            MessageKind::ToolCall(call) if call.name == ToolName::Write => Some(call),
            _ => None,
        })
        .unwrap();
    assert_eq!(write.edits[0].change, FileChange::Created);
    assert_eq!(
        write.edits[0].hunks[0].lines,
        [DiffLine::Added(
            "export const health = () => ({ status: \"ok\" });".into()
        )]
    );
}

#[test]
fn a_stored_claude_tool_output_is_resolved_into_its_result() {
    let main = fixture(MAIN);
    let read = read_whole(&main);
    let stored = fs::read_to_string(
        main.path
            .with_extension("")
            .join("tool-results/toolu_01FX01000000000000000013.txt"),
    )
    .unwrap();
    let output = read
        .messages
        .iter()
        .find_map(|m| match &m.kind {
            MessageKind::ToolCall(call) if call.call_id == "toolu_01FX01000000000000000013" => {
                call.output.as_ref()
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(output.text, stored);
    assert!(output.text.contains("bergamotlantern"));
    assert!(!output.text.contains("<persisted-output>"));
}

#[test]
fn claude_subagents_link_to_their_parent_session_and_spawning_call() {
    let parent = read_whole(&fixture(MAIN));
    let spawning: Vec<&str> = parent
        .messages
        .iter()
        .filter_map(|m| match &m.kind {
            MessageKind::ToolCall(call) if call.name == ToolName::Agent => {
                Some(call.call_id.as_str())
            }
            _ => None,
        })
        .collect();
    for (agent, call, agent_type, description, task) in [
        (
            AGENT_1,
            spawning[0],
            "general-purpose",
            "Survey ranking call sites",
            "List every caller of rank()",
        ),
        (
            AGENT_2,
            spawning[1],
            "Explore",
            "Check the ranking docs",
            "Read docs/ranking.md",
        ),
    ] {
        let read = read_whole(&fixture(agent));
        assert_eq!(read.session.id, agent);
        assert_eq!(read.session.kind, SessionKind::Subagent);
        let link = read.session.subagent.as_ref().unwrap();
        assert_eq!(link.parent_id, MAIN);
        assert_eq!(link.spawned_by.as_deref(), Some(call));
        assert_eq!(link.agent_type.as_deref(), Some(agent_type));
        assert_eq!(link.description.as_deref(), Some(description));
        // The task the parent agent gave is the agent's, not the person's.
        assert_eq!(read.messages[0].author, Author::Agent);
        assert!(text_of(&read.messages[0]).starts_with(task));
        assert_eq!(read.session.title(), None);
    }

    // A missing metadata file still links the subagent to its parent.
    let dir = tempfile::tempdir().unwrap();
    let subagents = dir.path().join(MAIN).join("subagents");
    fs::create_dir_all(&subagents).unwrap();
    fs::copy(
        fixture(AGENT_1).path,
        subagents.join(format!("agent-{AGENT_1}.jsonl")),
    )
    .unwrap();
    let read = read_whole(&listed(dir.path())[0]);
    let link = read.session.subagent.unwrap();
    assert_eq!((link.parent_id.as_str(), link.spawned_by), (MAIN, None));
}

#[test]
fn claude_titles_come_from_the_last_custom_and_ai_title_records() {
    let main = read_whole(&fixture(MAIN)).session;
    assert_eq!(main.titles.custom.as_deref(), Some("Fix search ranking"));
    assert_eq!(
        main.titles.generated.as_deref(),
        Some("Improve search result ranking")
    );
    assert_eq!(main.title().as_deref(), Some("Fix search ranking"));
    let robust = read_whole(&fixture(ROBUST)).session;
    assert_eq!(robust.titles.custom, None);
    assert_eq!(
        robust.titles.generated.as_deref(),
        Some("Check the reader against odd records")
    );
    let rewind = read_whole(&fixture(REWIND)).session;
    assert_eq!(
        (
            rewind.titles.custom.as_deref(),
            rewind.titles.generated.as_deref()
        ),
        (None, None)
    );
    assert_eq!(
        rewind.title().as_deref(),
        Some("Add a date filter to search")
    );
}

#[test]
fn a_claude_sessions_kind_follows_its_first_entrypoint() {
    for (entrypoint, expected) in [
        (Some("cli"), SessionKind::Mine),
        (Some("claude-desktop"), SessionKind::Mine),
        (Some("claude-vscode"), SessionKind::Mine),
        (Some("local-agent"), SessionKind::Mine),
        (Some("sdk-cli"), SessionKind::Headless),
        (Some("sdk-ts"), SessionKind::Headless),
        (Some("sdk-py"), SessionKind::Headless),
        (Some("claude-code-github-action"), SessionKind::Headless),
        (
            Some("an-entrypoint-from-a-later-release"),
            SessionKind::Mine,
        ),
        (None, SessionKind::Mine),
    ] {
        assert_eq!(kind(entrypoint), expected, "{entrypoint:?}");
    }

    // A print-mode run resumed in the CLI is still the run it started as.
    let dir = tempfile::tempdir().unwrap();
    let mut first = record(
        "user",
        "u1",
        None,
        json!({ "message": { "role": "user", "content": "go" } }),
    );
    first["entrypoint"] = json!("sdk-cli");
    let later = record(
        "user",
        "u2",
        Some("u1"),
        json!({ "message": { "role": "user", "content": "again" } }),
    );
    let file = transcript(
        dir.path(),
        "c1a0de00-0000-4000-8000-0000000000a2",
        &[first, later],
    );
    assert_eq!(read_whole(&file).session.kind, SessionKind::Headless);
}

#[test]
fn claude_context_is_never_the_persons_and_a_compaction_is_a_marker_with_its_summary() {
    let read = read_whole(&fixture(CONTEXT));
    let labelled: Vec<(&str, Option<ContextKind>, &str)> = read
        .messages
        .iter()
        .map(|m| (author_tag(m.author), m.context, kind_tag(m)))
        .collect();
    use ContextKind::*;
    assert_eq!(
        labelled,
        [
            ("context", Some(SystemReminder), "text"),
            ("context", Some(CommandWrapper), "text"),
            ("context", Some(CommandWrapper), "text"),
            ("context", Some(CommandWrapper), "text"),
            ("person", None, "text"),
            ("context", Some(HookOutput), "text"),
            ("agent", None, "thinking"),
            ("agent", None, "text"),
            ("context", Some(HookOutput), "text"),
            ("person", None, "text"),
            ("agent", None, "toolCall"),
            ("agent", None, "text"),
            ("context", Some(Other), "marker"),
            ("context", Some(SystemReminder), "text"),
            ("person", None, "text"),
            ("agent", None, "toolCall"),
            ("agent", None, "text"),
        ]
    );
    let typed: Vec<&str> = read
        .messages
        .iter()
        .filter(|m| m.author == Author::Person)
        .map(text_of)
        .collect();
    assert_eq!(
        typed,
        [
            "Walk me through how packages/api is laid out.",
            "Which file registers the routes?",
            "Add a health route."
        ]
    );
    assert!(text_of(&read.messages[8]).contains("lint:staged found no problems"));
    let MessageKind::Marker(marker) = &read.messages[12].kind else {
        panic!("the compaction boundary is a marker");
    };
    assert_eq!(marker.kind, MarkerKind::Compaction);
    assert!(
        marker
            .text
            .as_deref()
            .unwrap()
            .contains("Summary: the person asked how packages/api is laid out")
    );
    assert_eq!(
        read.session.title().as_deref(),
        Some("Explain the api package layout")
    );
}

#[test]
fn injected_claude_text_is_classified_as_context() {
    use ContextKind::*;
    for (text, expected) in [
        (
            "<system-reminder>\nThe user opened a file.\n</system-reminder>",
            Some(SystemReminder),
        ),
        (
            "<system-reminder>\nUserPromptSubmit hook success: ok\n</system-reminder>",
            Some(HookOutput),
        ),
        (
            "<system-reminder>SessionStart:startup hook additional context: x</system-reminder>",
            Some(HookOutput),
        ),
        (
            "<command-name>/context</command-name>",
            Some(CommandWrapper),
        ),
        (
            "<command-message>init</command-message>\n<command-name>/init</command-name>",
            Some(CommandWrapper),
        ),
        (
            "<local-command-caveat>Caveat: …</local-command-caveat>",
            Some(CommandWrapper),
        ),
        (
            "<local-command-stdout>done</local-command-stdout>",
            Some(CommandWrapper),
        ),
        ("<bash-stdout>ok</bash-stdout>", Some(CommandWrapper)),
        ("<task-notification>\n<task-id>a1</task-id>", Some(Other)),
        (
            "<ide_opened_file>The user opened src/a.ts</ide_opened_file>",
            Some(Environment),
        ),
        ("[Request interrupted by user for tool use]", Some(Other)),
        (
            "  \n<system-reminder>late</system-reminder>",
            Some(SystemReminder),
        ),
        ("fix the <command-name> parser", None),
        ("Walk me through the code", None),
    ] {
        assert_eq!(context_kind(text), expected, "{text}");
    }
}

#[test]
fn a_claude_prompt_keeps_typed_text_apart_from_blocks_injected_into_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = transcript(
        dir.path(),
        "c1a0de00-0000-4000-8000-0000000000a3",
        &[
            record(
                "user",
                "u1",
                None,
                json!({ "message": { "role": "user", "content": [
                    { "type": "text", "text": "<ide_opened_file>The user opened src/a.ts</ide_opened_file>" },
                    { "type": "text", "text": "why does this fail?" },
                    { "type": "image", "source": { "type": "url", "url": "https://example.com/fixtures/shot.png" } },
                ] } }),
            ),
            record(
                "user",
                "u2",
                Some("u1"),
                json!({ "message": { "role": "user", "content": [{ "type": "text", "text": "[Request interrupted by user]" }] } }),
            ),
            record(
                "user",
                "u3",
                Some("u2"),
                json!({ "isMeta": true, "message": { "role": "user", "content": "Generated by a skill, not typed." } }),
            ),
            record(
                "assistant",
                "a1",
                Some("u3"),
                json!({ "message": { "id": "msg_x", "model": "<synthetic>", "content": [{ "type": "text", "text": "API Error: 529 overloaded" }], "usage": { "input_tokens": 0, "output_tokens": 0 } } }),
            ),
        ],
    );
    let read = read_whole(&file);
    let shape: Vec<(Author, Option<ContextKind>, &str)> = read
        .messages
        .iter()
        .map(|m| (m.author, m.context, text_of(m)))
        .collect();
    assert_eq!(
        shape,
        [
            (
                Author::Context,
                Some(ContextKind::Environment),
                "<ide_opened_file>The user opened src/a.ts</ide_opened_file>"
            ),
            (Author::Person, None, "why does this fail?"),
            (
                Author::Context,
                Some(ContextKind::Other),
                "[Request interrupted by user]"
            ),
            (
                Author::Context,
                Some(ContextKind::Other),
                "Generated by a skill, not typed."
            ),
            (
                Author::Context,
                Some(ContextKind::Other),
                "API Error: 529 overloaded"
            ),
        ]
    );
    let MessageKind::Text { images, .. } = &read.messages[1].kind else {
        panic!("text");
    };
    assert_eq!(
        images,
        &[Image::Remote {
            url: "https://example.com/fixtures/shot.png".into()
        }]
    );
    assert_eq!(read.session.title().as_deref(), Some("why does this fail?"));
    assert!(
        read.session.models.is_empty(),
        "a reply Claude Code wrote itself has no model"
    );
}

#[test]
fn claude_folders_come_from_the_records_not_the_store_folder_name() {
    let read = read_whole(&fixture(MULTIFOLDER));
    assert_eq!(
        read.session.folder.as_deref(),
        Some("/tmp/claudex-fixtures/harbor-cli")
    );
    assert_eq!(
        read.session.folders,
        [
            "/tmp/claudex-fixtures/harbor-cli",
            "/tmp/claudex-fixtures/scratch-notes"
        ]
    );
    assert_eq!(
        read.session.branch.as_deref(),
        Some("main"),
        "the branch it started on"
    );

    // Filed under a folder name that decodes to somewhere else entirely.
    let dir = tempfile::tempdir().unwrap();
    let misleading = dir.path().join("projects/-Users-someone-else-entirely");
    fs::create_dir_all(&misleading).unwrap();
    fs::copy(
        fixture(CONTEXT).path,
        misleading.join(format!("{CONTEXT}.jsonl")),
    )
    .unwrap();
    let read = read_whole(&listed(dir.path())[0]);
    assert_eq!(
        read.session.folder.as_deref(),
        Some("/tmp/claudex-fixtures/quartz-app/packages/api")
    );
    assert_eq!(
        read.session.folders,
        ["/tmp/claudex-fixtures/quartz-app/packages/api"]
    );
}

#[test]
fn a_rewound_claude_prompt_keeps_both_attempts_with_the_abandoned_one_flagged() {
    let read = read_whole(&fixture(REWIND));
    let shape: Vec<(&str, bool, &str)> = read
        .messages
        .iter()
        .map(|m| (author_tag(m.author), m.abandoned, text_of(m)))
        .collect();
    assert_eq!(shape.len(), 8);
    let flagged: Vec<usize> = shape
        .iter()
        .enumerate()
        .filter(|(_, (_, abandoned, _))| *abandoned)
        .map(|(i, _)| i)
        .collect();
    assert_eq!(flagged, [3, 4]);
    assert_eq!(
        shape[3],
        (
            "person",
            true,
            "Use the juniperanvil index for created dates"
        )
    );
    assert_eq!(shape[4].0, "agent");
    assert_eq!(
        shape[5],
        ("person", false, "Filter by updated date instead")
    );
    assert_eq!(read.messages[0].context, Some(ContextKind::SystemReminder));
}

#[test]
fn only_the_records_of_a_rewound_claude_attempt_are_flagged_among_lines_that_are_not_records() {
    let dir = tempfile::tempdir().unwrap();
    let id = "c1a0de00-0000-4000-8000-0000000000a7";
    let path = project(dir.path()).join(format!("{id}.jsonl"));
    let prompt = |uuid: &str, parent: Option<&str>, text: &str| {
        record(
            "user",
            uuid,
            parent,
            json!({ "message": { "role": "user", "content": text } }),
        )
    };
    let reply = |uuid: &str, parent: &str, text: &str| {
        assistant(
            uuid,
            parent,
            &format!("msg_{uuid}"),
            json!({ "type": "text", "text": text }),
        )
    };
    let lines = [
        prompt("u1", None, "first").to_string(),
        reply("a1", "u1", "one").to_string(),
        prompt("u2", Some("a1"), "asked, then rewound").to_string(),
        "{\"type\":\"assistant\",\"message\":".to_owned(),
        reply("a2", "u2", "an answer nobody kept").to_string(),
        prompt("u3", Some("a1"), "asked again").to_string(),
        reply("a3", "u3", "kept").to_string(),
    ];
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    let read = read_whole(&listed(dir.path())[0]);
    let flags: Vec<(bool, bool)> = read
        .messages
        .iter()
        .map(|m| (is_malformed(m), m.abandoned))
        .collect();
    assert_eq!(
        flags,
        [
            (false, false),
            (false, false),
            (false, true),
            (true, false),
            (false, true),
            (false, false),
            (false, false),
        ]
    );
}

#[test]
fn claude_records_off_the_active_path_that_begin_with_a_result_are_not_abandoned() {
    // Parallel tool calls: the first result hangs off the first call, so it
    // is off the chain from the last record, but nothing was rewound.
    let dir = tempfile::tempdir().unwrap();
    let file = transcript(
        dir.path(),
        "c1a0de00-0000-4000-8000-0000000000a4",
        &[
            record(
                "user",
                "u1",
                None,
                json!({ "message": { "role": "user", "content": "read both" } }),
            ),
            assistant(
                "a1",
                "u1",
                "msg_1",
                json!({ "type": "tool_use", "id": "t1", "name": "Read", "input": { "file_path": "/w/a" } }),
            ),
            assistant(
                "a2",
                "a1",
                "msg_1",
                json!({ "type": "tool_use", "id": "t2", "name": "Read", "input": { "file_path": "/w/b" } }),
            ),
            tool_result("r1", "a1", "t1", "a"),
            tool_result("r2", "a2", "t2", "b"),
            assistant(
                "a3",
                "r2",
                "msg_2",
                json!({ "type": "text", "text": "both read" }),
            ),
        ],
    );
    let read = read_whole(&file);
    assert_eq!(read.messages.len(), 4);
    assert!(read.messages.iter().all(|m| !m.abandoned));
    let outputs: Vec<&str> = read
        .messages
        .iter()
        .filter_map(|m| match &m.kind {
            MessageKind::ToolCall(call) => call.output.as_ref().map(|o| o.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(outputs, ["a", "b"]);
    assert_eq!(
        read.session.usage[0].tokens.output, 4,
        "two replies, each counted once"
    );
}

#[test]
fn claude_plumbing_is_skipped_and_unknown_and_malformed_records_are_kept_and_counted() {
    let file = fixture(ROBUST);
    let read = read_whole(&file);
    assert_eq!(
        read.report,
        ReadReport {
            unrecognised: 1,
            malformed: 1
        }
    );
    let lines: Vec<String> = fs::read_to_string(&file.path)
        .unwrap()
        .lines()
        .map(str::to_owned)
        .collect();
    let unknown = read
        .messages
        .iter()
        .find_map(|m| match &m.kind {
            MessageKind::Unrecognised(record) if record.reason == UnrecognisedReason::Unknown => {
                Some((m, record))
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(unknown.1.record_type.as_deref(), Some("x-fixture-unknown"));
    assert_eq!(unknown.1.raw, lines[22], "kept exactly as recorded");
    assert_eq!(unknown.0.author, Author::Context);
    assert!(unknown.0.time.is_some());
    let malformed = read.messages.iter().position(is_malformed).unwrap();
    let MessageKind::Unrecognised(record) = &read.messages[malformed].kind else {
        unreachable!()
    };
    assert_eq!(
        (record.record_type.as_deref(), record.raw.as_str()),
        (None, lines[23].as_str())
    );
    // The read went on past the malformed line.
    assert_eq!(
        text_of(&read.messages[malformed + 1]),
        "Now try a file that exists."
    );
    let failed = read
        .messages
        .iter()
        .find_map(|m| match &m.kind {
            MessageKind::ToolCall(call) if call.source_name == "Bash" => call.output.as_ref(),
            _ => None,
        })
        .unwrap();
    assert_eq!(failed.status, ToolStatus::Failed);
    // Nothing came from the plumbing: every message is from a conversation
    // record, the unknown record, or the malformed line.
    assert_eq!(read.messages.len(), 8);
}

#[test]
fn lines_that_are_not_claude_records_and_records_of_unexpected_shape_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = project(dir.path()).join("c1a0de00-0000-4000-8000-0000000000a5.jsonl");
    fs::write(
        &path,
        "[1,2]\n42\n{\"type\":\"user\",\"message\":5}\n{\"type\":7}\n{\"type\":\"system\",\"subtype\":\"x-new\"}\n{\"type\":\"ai-title\",\"aiTitle\":\"Kept going\"}\n",
    )
    .unwrap();
    let read = read_whole(&listed(dir.path())[0]);
    let kept: Vec<(UnrecognisedReason, Option<&str>)> = read
        .messages
        .iter()
        .map(|m| match &m.kind {
            MessageKind::Unrecognised(record) => (record.reason, record.record_type.as_deref()),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    use UnrecognisedReason::*;
    assert_eq!(
        kept,
        [
            (Malformed, None),
            (Malformed, None),
            (Unknown, Some("user")),
            (Unknown, None),
            (Unknown, Some("system"))
        ]
    );
    assert_eq!(
        read.report,
        ReadReport {
            unrecognised: 3,
            malformed: 2
        }
    );
    assert_eq!(read.session.title().as_deref(), Some("Kept going"));
}

#[test]
fn an_unfinished_claude_line_is_left_for_a_later_read_that_returns_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let robust = fixture(ROBUST);
    let path = project(dir.path()).join(format!("{ROBUST}.jsonl"));
    fs::copy(&robust.path, &path).unwrap();
    let file = listed(dir.path()).into_iter().next().unwrap();

    let first = read_whole(&file);
    let contents = fs::read_to_string(&path).unwrap();
    let unfinished = contents.rsplit('\n').next().unwrap();
    assert!(!unfinished.is_empty());
    assert_eq!(
        first.position.offset,
        (contents.len() - unfinished.len()) as u64
    );

    let again = read(&ClaudeReader, &file, first.position).unwrap();
    assert!(again.messages.is_empty(), "still unfinished");
    assert_eq!(again.position, first.position);

    fs::write(&path, format!("{contents}ten.\"}},\"uuid\":\"c1a0de07-0000-4000-9000-00000000000c\",\"timestamp\":\"2026-11-18T12:00:20.685Z\"}}\n")).unwrap();
    let later = read(&ClaudeReader, &file, first.position).unwrap();
    assert_eq!(later.messages.len(), 1);
    assert_eq!(later.messages[0].author, Author::Person);
    assert_eq!(
        text_of(&later.messages[0]),
        "this line is still being written."
    );
    assert_eq!(later.messages[0].order, first.position.next_order);
    assert_eq!(later.position.offset, fs::metadata(&path).unwrap().len());
    assert_eq!(later.session.kind, SessionKind::Mine);
    assert_eq!(later.session.branch.as_deref(), Some("main"));
    assert!(
        read(&ClaudeReader, &file, later.position)
            .unwrap()
            .messages
            .is_empty()
    );
}

#[test]
fn a_claude_session_read_as_it_grows_adds_up_to_one_whole_read() {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("claude");
    copy_tree(&store().join("projects"), &copy.join("projects"));
    for figure in figures() {
        let id = figure["id"].as_str().unwrap();
        if id == LARGE {
            continue;
        }
        let file = listed(&copy)
            .into_iter()
            .find(|file| file.id == id)
            .unwrap();
        let contents = fs::read(&file.path).unwrap();
        let whole = read_whole(&file);
        let boundaries: Vec<usize> = contents
            .iter()
            .enumerate()
            .filter(|(_, b)| **b == b'\n')
            .map(|(i, _)| i + 1)
            .collect();
        for &split in &boundaries[..boundaries.len() - 1] {
            fs::write(&file.path, &contents[..split]).unwrap();
            let first = read_whole(&file);
            assert_eq!(first.position.offset, split as u64);
            fs::write(&file.path, &contents).unwrap();
            let second = read(&ClaudeReader, &file, first.position).unwrap();

            let what = format!("{id} split at byte {split}");
            assert_eq!(second.session.kind, whole.session.kind, "{what}: kind");
            assert_eq!(
                second.session.subagent, whole.session.subagent,
                "{what}: link"
            );
            assert_eq!(
                second.session.branch, whole.session.branch,
                "{what}: branch"
            );
            let mut merged = first.session.clone();
            merged.merge(second.session.clone());
            assert_eq!(merged.title(), whole.session.title(), "{what}: title");
            assert_eq!(merged.folder, whole.session.folder, "{what}: folder");
            assert_eq!(merged.folders, whole.session.folders, "{what}: folders");
            assert_eq!(merged.models, whole.session.models, "{what}: models");
            assert_eq!(
                merged.usage, whole.session.usage,
                "{what}: usage counted once per reply"
            );
            assert_eq!(merged.started, whole.session.started, "{what}: started");
            assert_eq!(
                merged.last_active, whole.session.last_active,
                "{what}: last active"
            );
            assert_eq!(
                second.position.offset, whole.position.offset,
                "{what}: offset"
            );

            // The same entries in the same order, a result whose call was in
            // the first read standing on its own in the second.
            let entries = |read: &SessionRead| -> Vec<(Author, &'static str, String)> {
                read.messages
                    .iter()
                    .filter(|m| !matches!(m.kind, MessageKind::ToolResult(_)))
                    .map(|m| (m.author, kind_tag(m), text_of(m).to_owned()))
                    .collect()
            };
            let mut parts = entries(&first);
            parts.extend(entries(&second));
            let summary_split = matches!(
                first.messages.last().map(|m| &m.kind),
                Some(MessageKind::Marker(Marker { text: None, .. }))
            );
            if summary_split {
                // Split between a compaction boundary and its summary: the
                // summary, whose boundary the second read does not have,
                // becomes a marker of its own rather than being lost.
                assert!(
                    matches!(
                        &second.messages[0].kind,
                        MessageKind::Marker(Marker { kind: MarkerKind::Compaction, text: Some(summary) }) if summary.contains("Summary:")
                    ),
                    "{what}: summary kept"
                );
                assert_eq!(parts.len(), entries(&whole).len() + 1, "{what}: messages");
            } else {
                assert_eq!(parts, entries(&whole), "{what}: messages");
            }
            let orders: Vec<u64> = first
                .messages
                .iter()
                .chain(&second.messages)
                .map(|m| m.order)
                .collect();
            assert_eq!(
                orders,
                (0..orders.len() as u64).collect::<Vec<_>>(),
                "{what}: numbering"
            );
        }
    }
}

#[test]
fn reading_part_way_through_a_claude_file_still_reports_the_whole_sessions_kind() {
    let dir = tempfile::tempdir().unwrap();
    let print = fixture(PRINT);
    let path = project(dir.path()).join(format!("{PRINT}.jsonl"));
    fs::copy(&print.path, &path).unwrap();
    let end = fs::metadata(&path).unwrap().len();
    let mut contents = fs::read_to_string(&path).unwrap();
    contents.push_str("{\"type\":\"ai-title\",\"aiTitle\":\"TODO sweep\"}\n");
    fs::write(&path, contents).unwrap();
    let file = listed(dir.path()).into_iter().next().unwrap();
    let from = Position {
        offset: end,
        next_order: 3,
    };
    let later = read(&ClaudeReader, &file, from).unwrap();
    assert!(later.messages.is_empty());
    assert_eq!(later.session.kind, SessionKind::Headless);
    assert_eq!(later.session.branch.as_deref(), Some("HEAD"));
    assert_eq!(
        later.session.titles.generated.as_deref(),
        Some("TODO sweep")
    );
}

#[test]
fn a_compressed_claude_transcript_reads_like_its_plain_copy() {
    let dir = tempfile::tempdir().unwrap();
    let main = fixture(MAIN);
    let plain = fs::read(&main.path).unwrap();
    fs::write(
        dir.path().join(format!("{MAIN}.jsonl.zst")),
        zstd::encode_all(&plain[..], 3).unwrap(),
    )
    .unwrap();
    copy_tree(&main.path.with_extension(""), &dir.path().join(MAIN));
    let files = listed(dir.path());
    let compressed = files.iter().find(|file| file.id == MAIN).unwrap();
    assert!(compressed.compressed);
    let from_compressed = read_whole(compressed);
    let from_plain = read_whole(&main);
    assert_eq!(from_compressed.messages, from_plain.messages);
    assert_eq!(from_compressed.session, from_plain.session);
    assert_eq!(from_compressed.position, from_plain.position);
    assert_eq!(files.len(), 3, "its subagents are listed beside it");
}

#[test]
fn claude_sessions_are_listed_from_a_store_its_projects_one_project_or_a_flat_folder() {
    let projects = store().join("projects");
    assert_eq!(listed(&projects).len(), 11);
    let quartz = listed(&projects.join("-tmp-claudex-fixtures-quartz-app"));
    let ids: Vec<&str> = quartz.iter().map(|file| file.id.as_str()).collect();
    assert_eq!(ids, [MAIN, AGENT_1, AGENT_2]);
    for folder in [
        store(),
        projects.clone(),
        projects.join("-tmp-claudex-fixtures-quartz-app"),
    ] {
        assert!(
            ClaudeReader.recognises(&folder).unwrap(),
            "{}",
            folder.display()
        );
    }

    // A flat folder of transcripts, such as a backup (D-67).
    let dir = tempfile::tempdir().unwrap();
    for id in [CONTEXT, PRINT] {
        fs::copy(fixture(id).path, dir.path().join(format!("{id}.jsonl"))).unwrap();
    }
    fs::write(dir.path().join("notes.jsonl"), "{}\n").unwrap();
    fs::write(dir.path().join(format!("{MAIN}.json")), "{}\n").unwrap();
    let flat: Vec<String> = listed(dir.path()).into_iter().map(|file| file.id).collect();
    assert_eq!(flat, [CONTEXT, PRINT]);
    assert!(ClaudeReader.recognises(dir.path()).unwrap());
}

#[test]
fn claude_listing_reads_names_not_records_and_passes_over_other_sources() {
    let dir = tempfile::tempdir().unwrap();
    let path = project(dir.path()).join("c1a0de00-0000-4000-8000-0000000000a6.jsonl");
    fs::write(&path, b"\x00not a transcript at all\xff").unwrap();
    let files = listed(dir.path());
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].size, 25);

    let codex = store().join("../codex");
    assert!(!ClaudeReader.recognises(&codex).unwrap());
    assert!(listed(&codex).is_empty());
}

#[test]
fn the_plain_newest_copy_of_a_claude_session_is_listed_once() {
    let dir = tempfile::tempdir().unwrap();
    let contents = fs::read(fixture(PRINT).path).unwrap();
    let base = SystemTime::UNIX_EPOCH + Duration::from_secs(1_795_000_000);
    let put = |folder: &str, name: String, bytes: Vec<u8>, age: u64| {
        let folder = dir.path().join("projects").join(folder);
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        fs::write(&path, bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(base - Duration::from_secs(age))
            .unwrap();
        path
    };
    put("a-older", format!("{PRINT}.jsonl"), contents.clone(), 60);
    let newest = put("b-newest", format!("{PRINT}.jsonl"), contents.clone(), 30);
    put(
        "c-compressed",
        format!("{PRINT}.jsonl.zst"),
        zstd::encode_all(&contents[..], 3).unwrap(),
        0,
    );
    let files = listed(dir.path());
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, newest);
    assert!(!files[0].compressed);
}

#[test]
fn a_missing_claude_folder_is_not_recognised_and_cannot_be_listed() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("gone");
    assert!(!ClaudeReader.recognises(&gone).unwrap());
    let error = ClaudeReader.list(&gone).unwrap_err();
    assert_eq!(error.error.kind(), io::ErrorKind::NotFound);
    assert_eq!(error.path, gone);
    let file = dir.path().join("a-file");
    fs::write(&file, "").unwrap();
    assert!(!ClaudeReader.recognises(&file).unwrap());
    assert!(
        !ClaudeReader.recognises(dir.path()).unwrap(),
        "an empty folder"
    );
}

#[test]
fn reading_the_claude_fixture_store_changes_none_of_its_files() {
    let before = snapshot(&store());
    for file in listed(&store()) {
        read_whole(&file);
    }
    assert_eq!(snapshot(&store()), before);
}

/// The memory ceiling a read is held to (NFR-11): the most working memory it
/// may use beyond the messages it returns, which is nothing in proportion to
/// the file. A line is held while it is read and parsed, up to three times
/// its length: the line buffer, which grows by doubling, and one string
/// being unescaped out of it. The messages are held twice for a moment while
/// their results are paired. A megabyte covers buffers and the few bytes per
/// record a read keeps to finish its messages.
fn within_memory_ceiling(used: MemoryUse, longest_line: usize, messages: usize) -> bool {
    used.working() <= 3 * longest_line + 2 * messages * size_of::<Message>() + MB
}

#[test]
fn the_claude_two_megabyte_line_reads_within_a_memory_ceiling() {
    let file = fixture(LARGE);
    let longest = fs::read_to_string(&file.path)
        .unwrap()
        .lines()
        .map(str::len)
        .max()
        .unwrap();
    assert!(longest > 2 * MB);
    let (read, used) = measure_memory(|| read_whole(&file));
    let output = read
        .messages
        .iter()
        .find_map(|m| match &m.kind {
            MessageKind::ToolCall(call) => call.output.as_ref(),
            _ => None,
        })
        .unwrap();
    assert!(
        output
            .text
            .trim_end()
            .ends_with("out of memory (ultramarinefinch)")
    );
    assert!(output.text.len() > MB);
    assert!(
        within_memory_ceiling(used, longest, read.messages.len()),
        "{used:?}"
    );
    // The line holds its megabyte of output twice; the read keeps it once.
    assert!(used.retained < longest * 2 / 3, "{used:?}");
    assert!(used.peak < 4 * longest, "{used:?}");
}

#[test]
fn a_32_mb_claude_session_reads_within_a_memory_ceiling() {
    let dir = tempfile::tempdir().unwrap();
    let path = project(dir.path()).join("c1a0de00-0000-4000-8000-0000000000b1.jsonl");
    let generated: GeneratedSession = write_claude_session(&path, 32 * MB as u64);
    assert!(generated.bytes >= 32 * MB as u64);
    let file = listed(dir.path()).into_iter().next().unwrap();
    let (read, used) = measure_memory(|| read_whole(&file));

    assert_eq!(read.messages.len() as u64, generated.messages);
    assert_eq!(read.report, ReadReport::default());
    assert_eq!(read.position.offset, generated.bytes);
    assert_eq!(
        read.messages.iter().filter(|m| m.usage.is_some()).count() as u64,
        generated.replies
    );
    assert!(read.messages.iter().all(|m| !m.abandoned));
    assert_eq!(
        read.session
            .title()
            .map(|title| title.starts_with("Turn 0:")),
        Some(true)
    );
    assert_eq!(read.session.folder.as_deref(), Some(GENERATED_FOLDER));
    let longest = usize::try_from(generated.longest_line).unwrap();
    assert!(
        within_memory_ceiling(used, longest, read.messages.len()),
        "{used:?}"
    );
    // What the read returns is the session's own content, well under the
    // file: the rest is plumbing and outputs recorded twice.
    let bytes = usize::try_from(generated.bytes).unwrap();
    assert!(used.peak < bytes / 5 * 3, "{used:?} for {bytes} bytes");
}
