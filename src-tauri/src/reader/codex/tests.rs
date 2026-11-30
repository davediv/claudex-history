//! The Codex reader against the fixture store (`fixtures/codex`) and
//! generated rollouts. The fixture store is read in place and never written;
//! tests that change a store work on a copy in a temporary folder.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::*;
use crate::model::{
    Author, DiffLine, FileChange, MarkerKind, Message, MessageKind, Session, SessionKind,
    TokenCounts, ToolName, ToolStatus, UnrecognisedReason,
};
use crate::reader::{Position, ReadReport, SessionRead, read};

const CLI_MAIN: &str = "c0de0000-0000-7000-8000-000000000001";
const SUBAGENT: &str = "c0de0000-0000-7000-8000-000000000002";
const VSCODE: &str = "c0de0000-0000-7000-8000-000000000004";
const GUARDIAN: &str = "c0de0000-0000-7000-8000-000000000005";
const EXEC: &str = "c0de0000-0000-7000-8000-000000000006";
const MCP: &str = "c0de0000-0000-7000-8000-000000000007";
const ARCHIVED: &str = "c0de0000-0000-7000-8000-000000000008";
const COMPACT: &str = "c0de0000-0000-7000-8000-000000000009";
const LEGACY: &str = "c0de0000-0000-7000-8000-000000000010";
const GHOST: &str = "c0de0000-0000-7000-8000-000000000099";

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures")
}

/// The fixture Codex store, read in place.
fn store() -> PathBuf {
    fixtures().join("codex")
}

/// The Codex sessions of `fixtures/expected.json`.
fn expected_sessions() -> Vec<Value> {
    let text = fs::read_to_string(fixtures().join("expected.json")).unwrap();
    let all: Value = serde_json::from_str(&text).unwrap();
    all["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|session| session["source"] == "codex")
        .cloned()
        .collect()
}

fn listed(reader: &CodexReader, folder: &Path) -> HashMap<String, SessionFile> {
    reader
        .list(folder)
        .unwrap()
        .into_iter()
        .map(|file| (file.id.clone(), file))
        .collect()
}

fn read_whole(reader: &CodexReader, file: &SessionFile) -> SessionRead {
    read(reader, file, Position::START).unwrap()
}

/// A listing of the rollout at `path`.
fn session_file(id: &str, path: PathBuf) -> SessionFile {
    let metadata = fs::metadata(&path).unwrap();
    SessionFile {
        source: SOURCE,
        id: id.to_owned(),
        compressed: path.extension().is_some_and(|ext| ext == "zst"),
        size: metadata.len(),
        modified: Timestamp::from(metadata.modified().unwrap()),
        path,
    }
}

/// A rollout's records, decompressed when stored compressed.
fn records(file: &SessionFile) -> Vec<u8> {
    let bytes = fs::read(&file.path).unwrap();
    if file.compressed {
        zstd::decode_all(bytes.as_slice()).unwrap()
    } else {
        bytes
    }
}

/// The byte offset just after the first `count` lines of `records`.
fn after_lines(records: &[u8], count: usize) -> u64 {
    let end = records
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'\n')
        .nth(count - 1)
        .map(|(index, _)| index + 1)
        .unwrap();
    end as u64
}

/// Copies the folder tree at `from` into `to`.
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

/// A copy of the fixture store in a temporary folder, to change freely.
fn store_copy() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy_tree(&store(), dir.path());
    dir
}

/// Each path under a folder, with its content hash (files only) and modified
/// time.
type Snapshot = BTreeMap<PathBuf, (Option<u64>, SystemTime)>;

/// A message kind's name in the fixture figures, and how to tell it.
type KindFigure = (&'static str, fn(&MessageKind) -> bool);

/// Every file and folder under `root`, with a hash of each file's content
/// and each entry's modified time: two snapshots differ when anything was
/// created, changed or deleted there (NFR-01).
fn snapshot(root: &Path) -> Snapshot {
    fn visit(root: &Path, dir: &Path, into: &mut Snapshot) {
        let metadata = fs::metadata(dir).unwrap();
        let relative = dir.strip_prefix(root).unwrap().to_owned();
        into.insert(relative, (None, metadata.modified().unwrap()));
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(root, &path, into);
            } else {
                let mut hasher = DefaultHasher::new();
                hasher.write(&fs::read(&path).unwrap());
                let modified = fs::metadata(&path).unwrap().modified().unwrap();
                let relative = path.strip_prefix(root).unwrap().to_owned();
                into.insert(relative, (Some(hasher.finish()), modified));
            }
        }
    }
    let mut entries = BTreeMap::new();
    visit(root, root, &mut entries);
    entries
}

/// Messages other than malformed lines, which the fixture figures leave out.
fn counted(read: &SessionRead) -> Vec<&Message> {
    read.messages
        .iter()
        .filter(|message| {
            !matches!(&message.kind, MessageKind::Unrecognised(record)
                if record.reason == UnrecognisedReason::Malformed)
        })
        .collect()
}

/// A message's author, context label and kind, for comparing sequences.
fn describe(message: &Message) -> String {
    let name = |value: Value| value.as_str().unwrap_or_default().to_owned();
    let mut parts = vec![name(serde_json::to_value(message.author).unwrap())];
    if let Some(context) = message.context {
        parts.push(name(serde_json::to_value(context).unwrap()));
    }
    parts.push(match &message.kind {
        MessageKind::Text { .. } => "text".into(),
        MessageKind::Thinking { .. } => "thinking".into(),
        MessageKind::ToolCall(call) => format!(
            "{} {}",
            name(serde_json::to_value(call.name).unwrap()),
            call.source_name
        ),
        MessageKind::ToolResult(_) => "toolResult".into(),
        MessageKind::Marker(marker) => {
            format!(
                "marker {}",
                name(serde_json::to_value(marker.kind).unwrap())
            )
        }
        MessageKind::Unrecognised(_) => "unrecognised".into(),
    });
    parts.join(" ")
}

fn tokens_of(value: &Value) -> TokenCounts {
    let count = |key: &str| value[key].as_u64().unwrap();
    let tokens = TokenCounts {
        input: count("input"),
        cache_read: count("cacheRead"),
        cache_write: count("cacheWrite"),
        output: count("output"),
        reasoning: count("reasoning"),
    };
    assert_eq!(
        tokens.input + tokens.cache_read + tokens.cache_write + tokens.output,
        count("total")
    );
    tokens
}

fn without_usage(messages: &[Message]) -> Vec<Message> {
    messages
        .iter()
        .cloned()
        .map(|message| Message {
            usage: None,
            ..message
        })
        .collect()
}

#[test]
fn the_codex_store_lists_ten_sessions_from_eleven_rollouts() {
    let reader = CodexReader::new();
    assert_eq!(reader.source().id(), "codex");
    assert_eq!(reader.name(), "Codex");
    assert!(reader.recognises(&store()).unwrap());

    let files = reader.list(&store()).unwrap();
    let mut ids: Vec<&str> = files.iter().map(|file| file.id.as_str()).collect();
    ids.sort_unstable();
    let mut expected: Vec<String> = expected_sessions()
        .iter()
        .map(|session| session["id"].as_str().unwrap().to_owned())
        .collect();
    expected.sort_unstable();
    assert_eq!(ids, expected);
    assert!(!ids.contains(&GHOST), "the ghost thread has no rollout");

    let files: HashMap<&str, &SessionFile> =
        files.iter().map(|file| (file.id.as_str(), file)).collect();
    let vscode = files[VSCODE];
    assert!(!vscode.compressed, "the plain twin wins (D-75)");
    assert_eq!(vscode.path.extension().unwrap(), "jsonl");
    assert!(
        files[ARCHIVED]
            .path
            .starts_with(store().join("archived_sessions")),
        "archived rollouts are listed (D-47)"
    );
    assert!(files[CLI_MAIN].compressed);
    for file in files.values() {
        assert_eq!(file.source, SOURCE);
        assert_eq!(file.size, fs::metadata(&file.path).unwrap().len());
    }
}

#[test]
fn every_codex_fixture_session_reads_with_its_expected_figures() {
    let reader = CodexReader::new();
    let files = listed(&reader, &store());
    let expected = expected_sessions();
    assert_eq!(expected.len(), 10);
    for want in &expected {
        let key = want["key"].as_str().unwrap();
        let file = &files[want["id"].as_str().unwrap()];
        let got = read_whole(&reader, file);
        let session = &got.session;

        // Kind and parent (D-74).
        assert_eq!(
            serde_json::to_value(session.kind).unwrap(),
            want["kind"],
            "{key} kind"
        );
        if session.kind == SessionKind::Subagent {
            let link = session.subagent.as_ref().unwrap();
            assert_eq!(Some(link.parent_id.as_str()), want["parent"].as_str());
        } else {
            assert_eq!(session.subagent, None, "{key}: only a subagent links");
        }

        // Title and where it came from (D-76).
        assert_eq!(session.title().as_deref(), want["title"].as_str(), "{key}");
        let title = want["title"].as_str();
        match want["titleFrom"].as_str().unwrap() {
            "session_index.jsonl (last entry)" => {
                assert_eq!(session.titles.custom.as_deref(), title, "{key}");
            }
            "threads.name" => {
                assert_eq!(session.titles.custom, None, "{key}");
                assert_eq!(session.titles.generated.as_deref(), title, "{key}");
            }
            "first typed prompt" => {
                assert_eq!(session.titles.custom, None, "{key}");
                assert_eq!(session.titles.generated, None, "{key}");
                assert_eq!(session.titles.first_prompt.as_deref(), title, "{key}");
            }
            "none" => assert_eq!(session.title(), None, "{key}"),
            other => panic!("{key}: unknown title source {other}"),
        }

        // Folders and branch.
        assert_eq!(
            session.folder.as_deref(),
            want["startFolder"].as_str(),
            "{key}"
        );
        let folders: Vec<&str> = want["folders"]
            .as_array()
            .unwrap()
            .iter()
            .map(|folder| folder.as_str().unwrap())
            .collect();
        assert_eq!(session.folders, folders, "{key}");
        assert_eq!(session.branch.as_deref(), want["branch"].as_str(), "{key}");

        // Messages.
        let messages = counted(&got);
        let counts = &want["messages"];
        assert_eq!(
            messages.len() as u64,
            want["messageCount"].as_u64().unwrap(),
            "{key} message count"
        );
        let count = |test: &dyn Fn(&Message) -> bool| {
            messages.iter().filter(|message| test(message)).count() as u64
        };
        let figure = |name: &str| counts[name].as_u64().unwrap();
        for (author, name) in [
            (Author::Person, "person"),
            (Author::Agent, "agent"),
            (Author::Context, "context"),
        ] {
            assert_eq!(count(&|m| m.author == author), figure(name), "{key} {name}");
        }
        let kinds: [KindFigure; 5] = [
            ("text", |kind| matches!(kind, MessageKind::Text { .. })),
            ("thinking", |kind| {
                matches!(kind, MessageKind::Thinking { .. })
            }),
            ("toolCall", |kind| matches!(kind, MessageKind::ToolCall(_))),
            ("marker", |kind| matches!(kind, MessageKind::Marker(_))),
            ("unrecognised", |kind| {
                matches!(kind, MessageKind::Unrecognised(_))
            }),
        ];
        for (name, is) in kinds {
            assert_eq!(count(&|m| is(&m.kind)), figure(name), "{key} {name}");
        }
        assert_eq!(count(&|m| m.abandoned), figure("abandoned"), "{key}");
        assert_eq!(
            count(&|m| matches!(m.kind, MessageKind::ToolResult(_))),
            0,
            "{key}: every result pairs with its call"
        );
        let results = reader
            .translate(file, 0)
            .unwrap()
            .messages
            .iter()
            .filter(|m| matches!(m.kind, MessageKind::ToolResult(_)))
            .count() as u64;
        assert_eq!(
            results,
            want["pairedToolResults"].as_u64().unwrap(),
            "{key}"
        );
        let orders: Vec<u64> = got.messages.iter().map(|m| m.order).collect();
        assert_eq!(orders, (0..got.messages.len() as u64).collect::<Vec<_>>());

        // Unrecognised, malformed and unfinished lines (NFR-08).
        assert_eq!(
            got.report,
            ReadReport {
                unrecognised: figure("unrecognised"),
                malformed: want["malformedLines"].as_u64().unwrap(),
            },
            "{key}"
        );
        let unfinished = got.position.offset < records(file).len() as u64;
        assert_eq!(
            unfinished,
            want["unfinishedLastLine"].as_bool().unwrap(),
            "{key}"
        );

        // Usage per model, and per turn on the marker that starts it (D-106).
        let by_model: HashMap<String, TokenCounts> = session
            .usage
            .iter()
            .map(|usage| (usage.model.clone().unwrap(), usage.tokens))
            .collect();
        let want_by_model: HashMap<String, TokenCounts> = want["tokensByModel"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(model, tokens)| (model.clone(), tokens_of(tokens)))
            .collect();
        assert_eq!(by_model, want_by_model, "{key} usage");
        let turns: Vec<&Message> = messages
            .iter()
            .copied()
            .filter(|m| {
                matches!(&m.kind, MessageKind::Marker(marker) if marker.kind == MarkerKind::TurnStarted)
            })
            .collect();
        let want_turns = want["turns"].as_array().cloned().unwrap_or_default();
        assert_eq!(turns.len(), want_turns.len(), "{key} turns");
        for (turn, want_turn) in turns.iter().zip(&want_turns) {
            let tokens = turn.usage.as_ref().map(|usage| usage.tokens);
            assert_eq!(
                tokens.unwrap_or_default(),
                tokens_of(&want_turn["tokens"]),
                "{key} turn {}",
                want_turn["turnId"]
            );
            if let Some(usage) = &turn.usage {
                assert_eq!(usage.model.as_deref(), want_turn["model"].as_str());
            }
        }
        assert!(
            messages
                .iter()
                .all(|m| m.usage.is_none() || turns.iter().any(|turn| std::ptr::eq(*turn, *m))),
            "{key}: a whole read puts usage on turn markers only"
        );
    }
}

#[test]
fn codex_records_are_read_in_recorded_order_with_context_apart() {
    let reader = CodexReader::new();
    let files = listed(&reader, &store());
    let got = read_whole(&reader, &files[CLI_MAIN]);
    let sequence: Vec<String> = got.messages.iter().map(describe).collect();
    assert_eq!(
        sequence,
        [
            "context marker turnStarted",
            "context developer text",
            "context environment text",
            "context developer text",
            "person text",
            "agent thinking",
            "agent command exec_command",
            "agent webSearch web_search",
            "agent webFetch web_search",
            "agent edit apply_patch",
            "agent text",
            "agent agent spawn_agent",
            "agent text",
            "agent text",
            "context marker turnStarted",
            "person text",
            "agent thinking",
            "agent edit apply_patch",
            "agent text",
        ]
    );
    let text = |index: usize| match &got.messages[index].kind {
        MessageKind::Text { text, .. } | MessageKind::Thinking { text } => text.clone(),
        other => panic!("expected text at {index}, got {other:?}"),
    };
    let call = |index: usize| match &got.messages[index].kind {
        MessageKind::ToolCall(call) => call.clone(),
        other => panic!("expected a tool call at {index}, got {other:?}"),
    };
    assert!(text(3).starts_with("# AGENTS.md instructions"));
    assert_eq!(
        text(4),
        "Profile the search ranking and plan the cobalt heron migration."
    );
    assert_eq!(
        text(5),
        "Measure first: run the ranking benchmark before changing the sort."
    );

    let exec = call(6);
    assert_eq!(exec.call_id, "call_FX0100000000000001");
    assert_eq!(exec.target.as_deref(), Some("bun run bench:rank"));
    let output = exec.output.unwrap();
    assert_eq!(output.status, ToolStatus::Succeeded);
    assert!(output.text.contains("rank x 1,204 ops/sec"));

    assert_eq!(
        call(7).target.as_deref(),
        Some("stable sort tie breaker updatedAt")
    );
    assert_eq!(
        call(8).target.as_deref(),
        Some("https://example.com/fixtures/stable-sort")
    );

    let patch = call(9);
    assert_eq!(patch.name, ToolName::Edit);
    assert_eq!(patch.target.as_deref(), Some("src/search/rank.ts"));
    assert_eq!(patch.edits.len(), 1);
    assert_eq!(patch.edits[0].change, FileChange::Modified);
    let lines = &patch.edits[0].hunks[0].lines;
    assert!(matches!(&lines[0], DiffLine::Removed(line) if line.contains("b.score - a.score);")));
    assert!(matches!(&lines[1], DiffLine::Added(line) if line.contains("b.updatedAt")));
    let patched = patch.output.unwrap();
    assert_eq!(patched.status, ToolStatus::Succeeded);
    assert_eq!(
        patched.text,
        "Success. Updated the following files:\nM src/search/rank.ts\n"
    );

    let spawn = call(11);
    assert_eq!(spawn.input["task_name"], "indexer");
    assert!(spawn.output.unwrap().text.contains("/root/indexer"));
    assert!(
        text(12).contains("heliotropecanyon"),
        "the subagent's report"
    );
    assert!(text(13).contains("cobalt heron migration plan"));

    let vscode = read_whole(&reader, &files[VSCODE]);
    let MessageKind::Text { images, .. } = &vscode.messages[3].kind else {
        panic!("expected the prompt with its image");
    };
    assert_eq!(vscode.messages[3].author, Author::Person);
    assert!(
        matches!(&images[..], [crate::model::Image::Inline { media_type, .. }] if media_type == "image/png")
    );
    let MessageKind::ToolCall(added) = &vscode.messages[5].kind else {
        panic!("expected the apply_patch call");
    };
    assert_eq!(added.edits[0].change, FileChange::Created);

    let compact = read_whole(&reader, &files[COMPACT]);
    let markers: Vec<(MarkerKind, Option<String>)> = compact
        .messages
        .iter()
        .filter_map(|m| match &m.kind {
            MessageKind::Marker(marker) => Some((marker.kind, marker.text.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        markers[2],
        (MarkerKind::TurnAborted, Some("interrupted".into()))
    );
    assert_eq!(markers[4].0, MarkerKind::Compaction);
    assert!(
        markers[4]
            .1
            .as_deref()
            .unwrap()
            .starts_with("Summary: the ranking flag")
    );
    let unknown = compact
        .messages
        .iter()
        .find_map(|m| match &m.kind {
            MessageKind::Unrecognised(record) if record.reason == UnrecognisedReason::Unknown => {
                Some(record.clone())
            }
            _ => None,
        })
        .unwrap();
    assert_eq!(unknown.record_type.as_deref(), Some("x_fixture_unknown"));
    assert!(unknown.raw.contains("A record type no reader knows"));
}

#[test]
fn a_plain_codex_rollout_and_its_compressed_twin_read_identically() {
    let reader = CodexReader::new();
    let plain = listed(&reader, &store()).remove(VSCODE).unwrap();
    let compressed = session_file(VSCODE, plain.path.with_extension("jsonl.zst"));
    assert!(compressed.compressed && compressed.path.exists());

    let whole = read_whole(&reader, &plain);
    assert_eq!(read_whole(&reader, &compressed), whole);
    assert_eq!(whole.position.offset, plain.size);

    let middle = Position {
        offset: after_lines(&records(&plain), 12),
        next_order: 6,
    };
    let from_middle = read(&reader, &plain, middle).unwrap();
    assert_eq!(read(&reader, &compressed, middle).unwrap(), from_middle);
    assert_eq!(from_middle.position.offset, plain.size);
}

#[test]
fn the_2025_codex_schema_reads_into_the_same_model() {
    let reader = CodexReader::new();
    let file = listed(&reader, &store()).remove(LEGACY).unwrap();
    let got = read_whole(&reader, &file);
    assert_eq!(got.session.kind, SessionKind::Mine);
    assert_eq!(
        got.session.folder.as_deref(),
        Some("/tmp/claudex-fixtures/gone-project")
    );
    let started: Timestamp = "2025-09-14T12:00:00Z".parse().unwrap();
    assert_eq!(got.session.started, Some(started), "the first line's time");
    assert_eq!(got.session.last_active, Some(started));
    assert!(got.session.usage.is_empty() && got.session.models.is_empty());
    assert_eq!(
        got.messages.iter().map(describe).collect::<Vec<_>>(),
        ["context environment text", "person text", "agent text"]
    );
    assert!(got.messages.iter().all(|m| m.time.is_none()));
    assert_eq!(got.report, ReadReport::default());
}

#[test]
fn a_codex_read_from_an_offset_keeps_the_whole_sessions_kind_link_and_usage() {
    let dir = store_copy();
    let reader = CodexReader::new();
    let files = listed(&reader, dir.path());
    // (session, lines in the first read, stored compressed)
    for (id, first_lines, compressed) in [(CLI_MAIN, 17, false), (SUBAGENT, 10, true)] {
        let original = &files[id];
        let records = records(original);
        let name = original.path.file_name().unwrap().to_str().unwrap();
        let name = name.trim_end_matches(".zst");
        let name = if compressed {
            format!("{name}.zst")
        } else {
            name.to_owned()
        };
        let path = dir.path().join("split").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let write = |bytes: &[u8]| {
            let bytes = if compressed {
                zstd::encode_all(bytes, 3).unwrap()
            } else {
                bytes.to_vec()
            };
            fs::write(&path, bytes).unwrap();
            session_file(id, path.clone())
        };

        let split = after_lines(&records, first_lines) as usize;
        let first = read_whole(&reader, &write(&records[..split]));
        assert_eq!(first.position.offset, split as u64);
        let file = write(&records);
        let second = read(&reader, &file, first.position).unwrap();
        let whole = read_whole(&reader, &file);

        assert_eq!(second.session.kind, whole.session.kind, "{id}");
        assert_eq!(second.session.subagent, whole.session.subagent, "{id}");
        assert_eq!(
            second.session.branch, None,
            "{id}: the first line's branch belongs to the first read"
        );
        let mut merged: Session = first.session.clone();
        merged.merge(second.session.clone());
        assert_eq!(merged, whole.session, "{id}");

        let mut messages = first.messages.clone();
        messages.extend(second.messages.clone());
        assert_eq!(
            without_usage(&messages),
            without_usage(&whole.messages),
            "{id}"
        );
        assert_eq!(second.position, whole.position, "{id}");
    }
}

#[test]
fn the_same_codex_id_twice_is_listed_once_the_plain_newest_winning() {
    let dir = tempfile::tempdir().unwrap();
    let name = "rollout-2026-11-16T12-30-00-c0de0000-0000-7000-8000-000000000004";
    let day = dir.path().join("sessions/2026/11/16");
    let archived = dir.path().join("archived_sessions");
    fs::create_dir_all(&day).unwrap();
    fs::create_dir_all(&archived).unwrap();
    let at = |seconds: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(1_790_000_000 + seconds);
    let write = |path: PathBuf, modified: SystemTime| {
        fs::write(&path, b"{}\n").unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        path
    };
    let live = write(day.join(format!("{name}.jsonl")), at(10));
    let cold = write(day.join(format!("{name}.jsonl.zst")), at(30));
    let moved = write(archived.join(format!("{name}.jsonl")), at(20));
    let reader = CodexReader::new();
    let only = |reader: &CodexReader| {
        let files = reader.list(dir.path()).unwrap();
        assert_eq!(files.len(), 1);
        files[0].path.clone()
    };
    assert_eq!(only(&reader), moved, "the newest plain copy");

    File::options()
        .write(true)
        .open(&moved)
        .unwrap()
        .set_modified(at(5))
        .unwrap();
    assert_eq!(
        only(&reader),
        live,
        "plain wins over a newer compressed copy"
    );

    fs::remove_file(&live).unwrap();
    fs::remove_file(&moved).unwrap();
    assert_eq!(only(&reader), cold);
}

#[test]
fn a_folder_of_codex_rollouts_in_any_layout_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let nested = dir.path().join("session-cleanup/2026/11/16");
    fs::create_dir_all(&nested).unwrap();
    for path in [
        dir.path()
            .join("rollout-2026-11-01T10-00-00-c0de0000-0000-7000-8000-0000000000a1.jsonl"),
        nested.join("rollout-2026-11-16T10-00-00-c0de0000-0000-7000-8000-0000000000a2.jsonl.zst"),
        dir.path()
            .join("rollout-2026-11-02T10-00-00-older-id.jsonl"),
        dir.path().join("notes.jsonl"),
        dir.path().join("rollout-2026-11-03T10-00-00-.jsonl"),
    ] {
        fs::write(path, b"").unwrap();
    }
    let reader = CodexReader::new();
    assert!(reader.recognises(dir.path()).unwrap());
    let ids: Vec<String> = reader
        .list(dir.path())
        .unwrap()
        .into_iter()
        .map(|file| file.id)
        .collect();
    assert_eq!(
        ids,
        [
            "c0de0000-0000-7000-8000-0000000000a1",
            "c0de0000-0000-7000-8000-0000000000a2",
            "older-id",
        ]
    );

    let empty = tempfile::tempdir().unwrap();
    assert!(!reader.recognises(empty.path()).unwrap());
    assert!(!reader.recognises(&fixtures().join("claude")).unwrap());
    let missing = reader
        .recognises(&empty.path().join("missing"))
        .unwrap_err();
    assert_eq!(missing.error.kind(), io::ErrorKind::NotFound);
    assert!(reader.list(&empty.path().join("missing")).is_err());
}

#[test]
fn a_codex_rollout_belongs_to_the_store_above_its_folder() {
    let store = Path::new("/codex");
    assert_eq!(
        store_of(&store.join("sessions/2026/11/24/rollout-a.jsonl")),
        store
    );
    assert_eq!(
        store_of(&store.join("archived_sessions/rollout-a.jsonl")),
        store
    );
    assert_eq!(
        store_of(Path::new("/backup/rollout-a.jsonl")),
        Path::new("/backup")
    );
}

#[test]
fn codex_titles_absent_stale_or_unreadable_leave_sessions_untitled_without_error() {
    let reader = CodexReader::new();
    let untitled = |folder: &Path| {
        let files = reader.list(folder).unwrap();
        assert_eq!(files.len(), 10);
        for file in files {
            let session = read_whole(&reader, &file).session;
            assert_eq!(session.titles.custom, None, "{}", file.id);
            assert_eq!(session.titles.generated, None, "{}", file.id);
        }
    };

    let absent = store_copy();
    fs::remove_file(absent.path().join("session_index.jsonl")).unwrap();
    fs::remove_file(absent.path().join("state_5.sqlite")).unwrap();
    untitled(absent.path());

    let unreadable = store_copy();
    fs::write(
        unreadable.path().join("session_index.jsonl"),
        b"\x00garbage\n{\"id\":5}\n",
    )
    .unwrap();
    fs::write(
        unreadable.path().join("state_5.sqlite"),
        b"not a database at all",
    )
    .unwrap();
    untitled(unreadable.path());

    let not_files = store_copy();
    fs::remove_file(not_files.path().join("session_index.jsonl")).unwrap();
    fs::create_dir(not_files.path().join("session_index.jsonl")).unwrap();
    fs::remove_file(not_files.path().join("state_5.sqlite")).unwrap();
    fs::create_dir(not_files.path().join("state_5.sqlite")).unwrap();
    untitled(not_files.path());

    // A newer schema whose threads table is gone: only the newest is read.
    let newer = store_copy();
    fs::remove_file(newer.path().join("session_index.jsonl")).unwrap();
    rusqlite::Connection::open(newer.path().join("state_9.sqlite"))
        .unwrap()
        .execute_batch("CREATE TABLE other (x)")
        .unwrap();
    untitled(newer.path());
}

#[test]
fn codex_thread_titles_come_from_a_state_folder_kept_elsewhere() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let sqlite_home = dir.path().join("sqlite");
    copy_tree(&store(), &home);
    fs::create_dir(&sqlite_home).unwrap();
    fs::rename(
        home.join("state_5.sqlite"),
        sqlite_home.join("state_5.sqlite"),
    )
    .unwrap();

    let guardian = |reader: &CodexReader| {
        let file = listed(reader, &home).remove(GUARDIAN).unwrap();
        read_whole(reader, &file).session.titles.generated
    };
    assert_eq!(guardian(&CodexReader::new()), None);
    let moved = CodexReader::new().with_state_folder(&sqlite_home);
    assert_eq!(
        guardian(&moved).as_deref(),
        Some("Review the tag filter patch")
    );
}

#[test]
fn codex_titles_reload_when_the_session_index_changes() {
    let dir = store_copy();
    let reader = CodexReader::new();
    let file = listed(&reader, dir.path()).remove(EXEC).unwrap();
    assert_eq!(read_whole(&reader, &file).session.titles.custom, None);

    let mut index = File::options()
        .append(true)
        .open(dir.path().join("session_index.jsonl"))
        .unwrap();
    writeln!(index, r#"{{"id":"{EXEC}","thread_name":"Renamed later"}}"#).unwrap();
    assert_eq!(
        read_whole(&reader, &file).session.titles.custom.as_deref(),
        Some("Renamed later")
    );
}

#[test]
fn reading_the_codex_store_changes_no_file_in_it_sqlite_side_files_included() {
    let before = snapshot(&store());
    let reader = CodexReader::new();
    assert!(reader.recognises(&store()).unwrap());
    let files = reader.list(&store()).unwrap();
    for file in &files {
        let whole = read_whole(&reader, file);
        read(&reader, file, whole.position).unwrap();
        if file.id == GUARDIAN {
            assert_eq!(
                whole.session.titles.generated.as_deref(),
                Some("Review the tag filter patch"),
                "the state database was read"
            );
        }
    }
    let after = snapshot(&store());
    assert_eq!(after, before, "the store is unchanged (NFR-01)");
    for side in ["state_5.sqlite-wal", "state_5.sqlite-shm"] {
        assert!(!store().join(side).exists(), "{side} was created");
    }
}

#[test]
fn reading_codex_titles_beside_a_live_writer_changes_no_file() {
    let dir = store_copy();
    // Codex holds its database open, with writes not yet checkpointed.
    let writer = rusqlite::Connection::open(dir.path().join("state_5.sqlite")).unwrap();
    writer.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    writer
        .execute(
            "UPDATE threads SET name = 'Named in the WAL' WHERE id = ?1",
            [VSCODE],
        )
        .unwrap();
    assert!(dir.path().join("state_5.sqlite-wal").exists());
    assert!(dir.path().join("state_5.sqlite-shm").exists());

    let before = snapshot(dir.path());
    let reader = CodexReader::new();
    let files = listed(&reader, dir.path());
    for file in files.values() {
        read_whole(&reader, file);
    }
    let vscode = read_whole(&reader, &files[VSCODE]).session;
    assert_eq!(
        snapshot(dir.path()),
        before,
        "nothing changed beside the writer"
    );
    // The immutable read sees the database as of its last checkpoint.
    assert_eq!(vscode.titles.generated, None);
    assert_eq!(
        vscode.titles.custom.as_deref(),
        Some("Worktree search filters")
    );
    drop(writer);
}

#[test]
fn unknown_and_malformed_codex_records_are_kept_and_an_unfinished_line_waits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join("rollout-2026-11-28T10-00-00-c0de0000-0000-7000-8000-00000000beef.jsonl");
    let meta = json!({
        "timestamp": "2026-11-28T10:00:00Z", "type": "session_meta",
        "payload": { "id": "c0de0000-0000-7000-8000-00000000beef", "cwd": "/w", "source": "cli" }
    });
    let prompt = json!({
        "timestamp": "2026-11-28T10:00:01Z", "type": "response_item",
        "payload": { "type": "message", "role": "user",
                     "content": [{ "type": "input_text", "text": "first" }] }
    });
    let reply = json!({
        "timestamp": "2026-11-28T10:00:05Z", "type": "response_item",
        "payload": { "type": "message", "role": "assistant",
                     "content": [{ "type": "output_text", "text": "done" }] }
    })
    .to_string();
    let (written, unfinished) = reply.split_at(40);
    let lines = [
        meta.to_string(),
        prompt.to_string(),
        r#"{"timestamp":"2026-11-28T10:00:02Z","type":"x_new_record","payload":{}}"#.into(),
        "{not json".into(),
        r#"{"timestamp":"2026-11-28T10:00:03Z","type":"response_item","payload":{"type":"brand_new_item"}}"#.into(),
        r#"{"timestamp":"2026-11-28T10:00:04Z","type":"event_msg","payload":{"type":"brand_new_event"}}"#.into(),
    ];
    let complete = format!("{}\n", lines.join("\n"));
    fs::write(&path, format!("{complete}{written}")).unwrap();

    let reader = CodexReader::new();
    let file = session_file("c0de0000-0000-7000-8000-00000000beef", path.clone());
    let first = read_whole(&reader, &file);
    assert_eq!(
        first.messages.iter().map(describe).collect::<Vec<_>>(),
        [
            "person text",
            "context unrecognised",
            "context unrecognised",
            "context unrecognised",
            "context unrecognised",
        ]
    );
    let types: Vec<Option<String>> = first
        .messages
        .iter()
        .filter_map(|m| match &m.kind {
            MessageKind::Unrecognised(record) => Some(record.record_type.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        types,
        [
            Some("x_new_record".into()),
            None,
            Some("brand_new_item".into()),
            Some("brand_new_event".into()),
        ]
    );
    let MessageKind::Unrecognised(malformed) = &first.messages[2].kind else {
        unreachable!()
    };
    assert_eq!(malformed.reason, UnrecognisedReason::Malformed);
    assert_eq!(malformed.raw, "{not json");
    assert_eq!(
        first.report,
        ReadReport {
            unrecognised: 3,
            malformed: 1
        }
    );
    assert_eq!(
        first.position.offset,
        complete.len() as u64,
        "the unfinished line is not consumed"
    );

    let mut append = File::options().append(true).open(&path).unwrap();
    writeln!(append, "{unfinished}").unwrap();
    let later = read(&reader, &session_file(&file.id, path), first.position).unwrap();
    assert_eq!(
        later.messages.iter().map(describe).collect::<Vec<_>>(),
        ["agent text"]
    );
    assert_eq!(later.messages[0].order, 5);
    assert_eq!(later.session.kind, SessionKind::Mine);
}

#[test]
fn a_corrupt_or_truncated_codex_rollout_is_unreadable_without_stopping_the_listing() {
    let dir = store_copy();
    let reader = CodexReader::new();
    let files = listed(&reader, dir.path());
    let truncated = files[EXEC].path.clone();
    let corrupt = files[MCP].path.clone();
    let mut bytes = fs::read(&truncated).unwrap();
    bytes.truncate(bytes.len() - 40);
    fs::write(&truncated, bytes).unwrap();
    fs::write(&corrupt, b"this is not a zstd frame").unwrap();

    let files = reader.list(dir.path()).unwrap();
    assert_eq!(files.len(), 10, "the listing does not read the files");
    let mut unreadable = Vec::new();
    for file in &files {
        match read(&reader, file, Position::START) {
            Ok(_) => {}
            Err(error) => {
                assert_eq!(error.path, file.path);
                unreadable.push(error.path);
            }
        }
    }
    unreadable.sort();
    let mut expected = vec![truncated, corrupt];
    expected.sort();
    assert_eq!(unreadable, expected);
}

/// Writes a rollout of about 9 MB to `dir`, one of its lines over 2 MB
/// (D-12, NFR-11): turns of a prompt, reasoning, a command and its output and
/// a reply, each turn adding a fixed number of tokens.
fn large_rollout(dir: &Path) -> (PathBuf, u64, usize) {
    const LONG_OUTPUT: usize = 2 * 1024 * 1024 + 100;
    let path = dir.join("rollout-2026-11-28T10-00-00-c0de0000-0000-7000-8000-00000000f00d.jsonl");
    let mut out = std::io::BufWriter::new(File::create(&path).unwrap());
    let meta = json!({
        "timestamp": "2026-11-28T10:00:00Z", "type": "session_meta",
        "payload": { "id": "c0de0000-0000-7000-8000-00000000f00d", "cwd": "/w", "source": "cli" }
    });
    writeln!(out, "{meta}").unwrap();
    let filler = "lorem ipsum dolor sit amet ".repeat(40);
    let mut turns = 0u64;
    let mut written = 0usize;
    while written < 9 * 1024 * 1024 {
        turns += 1;
        let at = "2026-11-28T10:00:00Z";
        let call_id = format!("call_{turns}");
        let output = if turns == 50 {
            "x".repeat(LONG_OUTPUT)
        } else {
            filler.repeat(3)
        };
        let records = [
            json!({ "timestamp": at, "type": "event_msg", "payload": { "type": "task_started" } }),
            json!({ "timestamp": at, "type": "turn_context", "payload": { "model": "gpt-test", "cwd": "/w" } }),
            json!({ "timestamp": at, "type": "response_item", "payload": {
                "type": "message", "role": "user",
                "content": [{ "type": "input_text", "text": format!("prompt {turns} {filler}") }] } }),
            json!({ "timestamp": at, "type": "response_item", "payload": {
                "type": "reasoning", "summary": [{ "type": "summary_text", "text": filler }] } }),
            json!({ "timestamp": at, "type": "response_item", "payload": {
                "type": "function_call", "name": "exec_command", "call_id": call_id,
                "arguments": json!({ "cmd": "cat log" }).to_string() } }),
            json!({ "timestamp": at, "type": "response_item", "payload": {
                "type": "function_call_output", "call_id": call_id, "output": output } }),
            json!({ "timestamp": at, "type": "response_item", "payload": {
                "type": "message", "role": "assistant",
                "content": [{ "type": "output_text", "text": filler }] } }),
            json!({ "timestamp": at, "type": "event_msg", "payload": { "type": "token_count", "info": {
                "total_token_usage": {
                    "input_tokens": turns * 1_000, "cached_input_tokens": turns * 600,
                    "output_tokens": turns * 50, "reasoning_output_tokens": turns * 10 } } } }),
        ];
        for record in records {
            let text = record.to_string();
            written += text.len() + 1;
            writeln!(out, "{text}").unwrap();
        }
    }
    out.flush().unwrap();
    (path, turns, LONG_OUTPUT)
}

#[test]
fn a_generated_9_mb_codex_rollout_with_a_2_mb_line_reads() {
    let dir = tempfile::tempdir().unwrap();
    let (path, turns, long_output) = large_rollout(dir.path());
    let compressed_path = path.with_extension("jsonl.zst");
    fs::write(
        &compressed_path,
        zstd::encode_all(fs::read(&path).unwrap().as_slice(), 3).unwrap(),
    )
    .unwrap();
    let id = "c0de0000-0000-7000-8000-00000000f00d";
    let plain = session_file(id, path);
    assert!(plain.size > 9 * 1024 * 1024);

    let reader = CodexReader::new();
    let got = read_whole(&reader, &plain);
    assert_eq!(got.messages.len() as u64, turns * 5);
    assert_eq!(got.report, ReadReport::default());
    assert_eq!(got.position.offset, plain.size);
    let longest = got
        .messages
        .iter()
        .filter_map(|m| match &m.kind {
            MessageKind::ToolCall(call) => call.output.as_ref().map(|output| output.text.len()),
            _ => None,
        })
        .max();
    assert_eq!(longest, Some(long_output));
    assert_eq!(
        got.session.usage[0].tokens,
        TokenCounts {
            input: turns * 400,
            cache_read: turns * 600,
            cache_write: 0,
            output: turns * 50,
            reasoning: turns * 10,
        }
    );

    let compressed = session_file(id, compressed_path);
    assert_eq!(read_whole(&reader, &compressed), got);
}
