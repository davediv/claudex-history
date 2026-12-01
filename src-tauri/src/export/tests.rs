use std::path::PathBuf;

use chrono::FixedOffset;
use tauri::Manager;

use super::*;
use crate::db::Library;
use crate::test_support::{app_with, indexed_corpus};

const CLAUDE: Source = Source::new("claudeCode");
const CODEX: Source = Source::new("codex");
/// `cc-main`: thinking, tool calls, an Edit with a structured patch, and two
/// subagents.
const CC_MAIN: &str = "c1a0de00-0000-4000-8000-000000000001";
/// `cc-context`: context the person did not type, and a compaction.
const CC_CONTEXT: &str = "c1a0de00-0000-4000-8000-000000000002";
/// `cc-rewind`: a prompt rewound and asked again.
const CC_REWIND: &str = "c1a0de00-0000-4000-8000-000000000003";
/// `cc-multifolder`: a Markdown-rich reply with fenced code.
const CC_MULTIFOLDER: &str = "c1a0de00-0000-4000-8000-000000000004";
/// `cx-cli-main`: Codex's tool calls, an apply_patch edit, and a subagent
/// with one of its own.
const CX_MAIN: &str = "c0de0000-0000-7000-8000-000000000001";

const EVERYTHING: ExportOptions = ExportOptions {
    tool_calls: true,
    thinking: true,
    mask: true,
};
const WITHOUT_TOOLS: ExportOptions = ExportOptions {
    tool_calls: false,
    thinking: true,
    mask: true,
};

/// Times shown two hours east of UTC, whatever zone the tests run in.
fn zone(_: &Timestamp) -> FixedOffset {
    FixedOffset::east_opt(2 * 3600).unwrap()
}

fn export(index: &Index, source: &Source, id: &str, options: ExportOptions) -> SessionMarkdown {
    session_markdown(index, source, id, options, zone)
        .unwrap()
        .unwrap()
}

/// Asserts `markdown` is the snapshot `name` (`snapshots/<name>.md`), or
/// writes it there when `UPDATE_SNAPSHOTS` is set.
fn assert_snapshot(name: &str, markdown: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("src/export/snapshots")
        .join(format!("{name}.md"));
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, markdown).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "{} cannot be read ({error}); run with UPDATE_SNAPSHOTS=1 to write it",
            path.display()
        )
    });
    assert!(
        markdown == expected,
        "the export differs from {}; run with UPDATE_SNAPSHOTS=1 to accept it",
        path.display()
    );
}

#[test]
fn a_session_exports_as_its_snapshot_from_each_source_with_and_without_tool_calls() {
    let (_corpus, _data, index) = indexed_corpus();
    for (name, source, id) in [
        ("claude-code-main", &CLAUDE, CC_MAIN),
        ("codex-main", &CODEX, CX_MAIN),
    ] {
        assert_snapshot(name, &export(&index, source, id, EVERYTHING).markdown);
        assert_snapshot(
            &format!("{name}-without-tool-calls"),
            &export(&index, source, id, WITHOUT_TOOLS).markdown,
        );
    }
}

#[test]
fn the_markdown_starts_with_the_header_then_each_message_under_its_author() {
    let (_corpus, _data, index) = indexed_corpus();
    let markdown = export(&index, &CLAUDE, CC_MAIN, WITHOUT_TOOLS).markdown;
    assert!(
        markdown.starts_with(
            "# Fix search ranking\n\n\
             - **Source:** Claude Code\n\
             - **Project:** quartz-app\n\
             - **Branch:** main\n\
             - **Started:** 2026-11-24 14:00 (UTC+02:00)\n\
             - **Last active:** 2026-11-24 14:02 (UTC+02:00)\n\
             - **Model:** claude-opus-4-5-20251101\n\n\
             ## You\n\n\
             Search results rank stale notes above fresh ones"
        ),
        "{markdown}"
    );
    assert!(markdown.contains("\n\n## Claude\n\n"));
    assert!(markdown.contains(
        "## You\n\nThanks. Keep the old ordering behind a flag for one release.\n\n## Claude\n\n"
    ));
    assert!(markdown.ends_with("CHANGELOG.md.\n"));

    let codex = export(&index, &CODEX, CX_MAIN, WITHOUT_TOOLS).markdown;
    assert!(codex.contains("- **Source:** Codex\n"));
    assert!(codex.contains("- **Models:** gpt-5.3-codex, gpt-5.1-codex\n"));
    assert!(codex.contains("\n\n## Codex\n\n"));
}

#[test]
fn included_tool_calls_show_their_input_output_diffs_and_subagents() {
    let (_corpus, _data, index) = indexed_corpus();
    let markdown = export(&index, &CLAUDE, CC_MAIN, EVERYTHING).markdown;
    assert!(markdown.contains(
        "**Tool call: Read** `/tmp/claudex-fixtures/quartz-app/src/search/rank.ts`\n\n\
         Input:\n\n```json\n{\n  \"file_path\": \"/tmp/claudex-fixtures/quartz-app/src/search/rank.ts\"\n}\n```\n\n\
         Output:\n\n```\n     1\texport function rank"
    ));
    assert!(markdown.contains(
        "**Tool call: Bash**\n\nCommand:\n\n```sh\nrg --count marzipanpylon src/ ; bun test src/search\n```"
    ));
    assert!(
        markdown
            .contains("`/tmp/claudex-fixtures/quartz-app/src/search/rank.ts`:\n\n```diff\n@@ -")
    );
    // The stored tool-result file's output, whole.
    assert!(markdown.contains("case 0001 returns the expected ranking order"));
    // Each subagent's transcript, quoted under the call that spawned it.
    let survey = markdown
        .find("**Tool call: Agent** `Survey ranking call sites`")
        .unwrap();
    let nested = markdown
        .find("> **Subagent transcript:** general-purpose: Survey ranking call sites\n>\n> ### Claude")
        .unwrap();
    assert!(survey < nested);
    assert!(markdown.contains("> **Subagent transcript:** Explore: Check the ranking docs"));

    let without = export(&index, &CLAUDE, CC_MAIN, WITHOUT_TOOLS).markdown;
    for gone in ["**Tool call:", "```diff", "Subagent transcript", "Output:"] {
        assert!(!without.contains(gone), "{gone} is left out");
    }

    // Codex: a subagent with one of its own, two levels deep.
    let codex = export(&index, &CODEX, CX_MAIN, EVERYTHING).markdown;
    assert!(codex.contains("**Tool call: apply_patch** `src/search/rank.ts`"));
    assert!(codex.contains("```diff\n"));
    assert!(codex.contains("> **Subagent transcript:** worker"));
    assert!(codex.contains("> > **Subagent transcript:** explorer"));
    assert!(codex.contains("> > #### Codex"));
}

#[test]
fn thinking_is_written_only_when_asked_for() {
    let (_corpus, _data, index) = indexed_corpus();
    let with = export(&index, &CLAUDE, CC_MAIN, WITHOUT_TOOLS).markdown;
    assert!(with.contains("> **Thinking**\n>\n> The ranking probably sorts by score alone."));
    let without = export(
        &index,
        &CLAUDE,
        CC_MAIN,
        ExportOptions {
            tool_calls: true,
            thinking: false,
            mask: true,
        },
    )
    .markdown;
    assert!(!without.contains("**Thinking**"));
    assert!(!without.contains("saffronglacier"));
    assert!(without.contains("**Tool call: Read**"));
}

#[test]
fn context_is_never_written_as_the_persons_message() {
    let (_corpus, _data, index) = indexed_corpus();
    let row = index.session_row(&CLAUDE, CC_CONTEXT).unwrap().unwrap();
    let messages = index.messages(row).unwrap();
    let context: Vec<&Message> = messages
        .iter()
        .filter(|message| {
            message.author == Author::Context && matches!(message.kind, MessageKind::Text { .. })
        })
        .collect();
    assert!(!context.is_empty());

    let markdown = export(&index, &CLAUDE, CC_CONTEXT, EVERYTHING).markdown;
    for message in &context {
        let MessageKind::Text { text, .. } = &message.kind else {
            unreachable!()
        };
        let line = text.lines().find(|line| line.trim().len() > 8).unwrap();
        assert!(!markdown.contains(line.trim()), "{line} is left out");
    }
    // A compaction is a labelled marker, with its summary.
    assert!(markdown.contains("> **Conversation compacted**"));

    // Copied alone, context is labelled as what it is, never as the person.
    let copied = message_markdown(&index, &CLAUDE, CC_CONTEXT, context[0].order)
        .unwrap()
        .unwrap();
    assert!(
        copied.starts_with("**System reminder**\n\n```\n"),
        "{copied}"
    );
    assert!(!copied.contains("You"));
}

#[test]
fn a_message_copies_as_its_markdown() {
    let (_corpus, _data, index) = indexed_corpus();
    let copy = |order| {
        message_markdown(&index, &CLAUDE, CC_MAIN, order)
            .unwrap()
            .unwrap()
    };
    assert_eq!(
        copy(0),
        "Search results rank stale notes above fresh ones, see the screenshot. Plan the cobalt \
         heron migration for the ranking module, then fix the ordering.\n\n\
         *[Image: image/png, not included]*"
    );
    assert_eq!(
        copy(14),
        "Done: `rank(notes, { legacy: true })` keeps the old order, and the flag is noted in \
         CHANGELOG.md."
    );
    assert!(copy(3).starts_with("**Tool call: Read** `/tmp/claudex-fixtures/"));
    assert!(copy(1).starts_with("> **Thinking**\n>\n> "));
    assert_eq!(
        message_markdown(&index, &CLAUDE, CC_MAIN, 9_999).unwrap(),
        None
    );
    assert_eq!(message_markdown(&index, &CLAUDE, "nope", 0).unwrap(), None);
}

#[test]
fn a_rewound_attempt_stays_in_place_quoted_and_labelled() {
    let (_corpus, _data, index) = indexed_corpus();
    let row = index.session_row(&CLAUDE, CC_REWIND).unwrap().unwrap();
    let abandoned = index
        .messages(row)
        .unwrap()
        .into_iter()
        .find_map(|message| match message.kind {
            MessageKind::Text { text, .. }
                if message.abandoned && message.author == Author::Person =>
            {
                Some(text)
            }
            _ => None,
        })
        .expect("an abandoned prompt");
    let markdown = export(&index, &CLAUDE, CC_REWIND, EVERYTHING).markdown;
    let label = markdown
        .find("> **Rewound attempt:** this prompt was rewound and asked again.\n>\n> ### You")
        .expect("the attempt is labelled");
    let prompt = markdown
        .find(&format!("> {}", abandoned.lines().next().unwrap()))
        .expect("its prompt is quoted");
    assert!(label < prompt);
}

#[test]
fn code_fences_are_kept_and_never_broken() {
    let (_corpus, _data, index) = indexed_corpus();
    let row = index.session_row(&CLAUDE, CC_MULTIFOLDER).unwrap().unwrap();
    let fenced_reply = index
        .messages(row)
        .unwrap()
        .into_iter()
        .find_map(|message| match message.kind {
            MessageKind::Text { text, .. }
                if message.author == Author::Agent && text.contains("```") =>
            {
                Some(text)
            }
            _ => None,
        })
        .expect("a reply with fenced code");
    let markdown = export(&index, &CLAUDE, CC_MULTIFOLDER, EVERYTHING).markdown;
    assert!(markdown.contains(fenced_reply.trim_end()));

    // A fence is longer than any run of backticks inside it.
    assert_eq!(fenced("", "a\n```\nb\n"), "````\na\n```\nb\n````");
    assert_eq!(fenced("json", "{}"), "```json\n{}\n```");
    assert_eq!(code("a`b"), "``a`b``");
    assert_eq!(code("`x"), "`` `x ``");
}

#[test]
fn a_hunk_header_says_where_it_starts_and_how_far_it_runs() {
    let hunk = DiffHunk {
        old_start: Some(3),
        new_start: Some(3),
        lines: vec![
            DiffLine::Context("import a".into()),
            DiffLine::Removed("let x = 1".into()),
            DiffLine::Added("let x = 2".into()),
            DiffLine::Added("let y = 3".into()),
        ],
    };
    assert_eq!(hunk_header(&hunk), "@@ -3,2 +3,3 @@");
    let unplaced = DiffHunk {
        old_start: None,
        ..hunk.clone()
    };
    assert_eq!(hunk_header(&unplaced), "@@");
    let edit = FileEdit {
        path: "src/old.ts".into(),
        change: FileChange::Moved {
            to: "src/new.ts".into(),
        },
        hunks: vec![hunk],
    };
    assert_eq!(edit_label(&edit), "`src/old.ts` → `src/new.ts`");
    assert_eq!(
        diff(&edit),
        "@@ -3,2 +3,3 @@\n import a\n-let x = 1\n+let x = 2\n+let y = 3"
    );
}

#[test]
fn a_file_name_comes_from_the_title_and_date() {
    let day = NaiveDate::from_ymd_opt(2026, 11, 24);
    assert_eq!(
        file_name(Some("Fix search ranking"), day),
        "Fix search ranking 2026-11-24.md"
    );
    assert_eq!(
        file_name(Some("  .env: read/write \"keys\"?\n"), day),
        "env read write keys 2026-11-24.md"
    );
    assert_eq!(file_name(None, day), "Untitled session 2026-11-24.md");
    assert_eq!(file_name(Some("///"), None), "Untitled session.md");
    let long = file_name(Some(&"word ".repeat(40)), day);
    assert!(long.chars().count() <= FILE_TITLE_MAX_CHARS + " 2026-11-24.md".len());
    assert!(long.ends_with("word 2026-11-24.md"));

    let (_corpus, _data, index) = indexed_corpus();
    assert_eq!(
        export(&index, &CLAUDE, CC_MAIN, EVERYTHING).file_name,
        "Fix search ranking 2026-11-24.md"
    );
}

#[test]
fn saving_writes_the_file_and_says_why_when_it_cannot() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Fix search ranking 2026-11-24.md");
    save(&path, "# Fix search ranking\n").unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "# Fix search ranking\n"
    );
    let nowhere = folder.path().join("no such folder/session.md");
    let reason = save(&nowhere, "# x\n").unwrap_err();
    assert!(reason.starts_with("It could not be saved to "), "{reason}");
    assert!(reason.contains("No such file or directory"), "{reason}");
}

#[test]
fn the_local_zone_is_a_real_offset() {
    let offset = local(&"2026-11-24T12:00:00Z".parse().unwrap());
    assert!(offset.local_minus_utc().abs() <= 14 * 3600);
}

#[test]
fn the_export_commands_serve_markdown_and_report_a_session_not_held() {
    let (_corpus, _data, index) = indexed_corpus();
    let app = app_with(index);
    let markdown =
        crate::bridge::session_markdown(app.state::<Library>(), CLAUDE, CC_MAIN.into(), EVERYTHING)
            .unwrap();
    assert!(markdown.starts_with("# Fix search ranking\n"));
    let copied =
        crate::bridge::message_markdown(app.state::<Library>(), CLAUDE, CC_MAIN.into(), 13)
            .unwrap();
    assert_eq!(
        copied,
        "Thanks. Keep the old ordering behind a flag for one release."
    );
    let missing =
        crate::bridge::session_markdown(app.state::<Library>(), CLAUDE, "nope".into(), EVERYTHING);
    assert_eq!(
        missing.unwrap_err().message,
        "This session is not in the library."
    );
    let options: ExportOptions = serde_json::from_value(
        serde_json::json!({ "toolCalls": false, "thinking": true, "mask": true }),
    )
    .unwrap();
    assert_eq!(options, WITHOUT_TOOLS);
}

/// `cc-secrets`: one planted fake secret of each format in D-87, beside
/// look-alikes that must stay as they are.
const CC_SECRETS: &str = "c1a0de00-0000-4000-8000-000000000009";

/// Every planted secret, and the text it can be told by in an unmasked
/// export: the private key's lines carry the Read tool's line numbers.
fn planted_secrets() -> Vec<(String, String)> {
    crate::test_support::expected()["secrets"]["planted"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(format, value)| {
            let secret = value.as_str().unwrap();
            let shown = match format.as_str() {
                "privateKey" => "-----BEGIN PRIVATE KEY-----".to_owned(),
                _ => secret.to_owned(),
            };
            (format.clone(), shown)
        })
        .collect()
}

#[test]
fn a_masked_export_holds_no_planted_secret_and_an_unmasked_one_holds_them_all() {
    let (_corpus, _data, index) = indexed_corpus();
    let masked = export(&index, &CLAUDE, CC_SECRETS, EVERYTHING).markdown;
    let original = export(
        &index,
        &CLAUDE,
        CC_SECRETS,
        ExportOptions {
            mask: false,
            ..EVERYTHING
        },
    )
    .markdown;
    for (format, secret) in planted_secrets() {
        assert!(
            !masked.contains(&secret),
            "{format} is in the masked export"
        );
        assert!(
            original.contains(&secret),
            "{format} is not in the original"
        );
    }
    assert!(masked.contains(mask::placeholder()));
    assert!(!original.contains(mask::placeholder()));
    for lookalike in [
        "3f9c2a7e5b1d4c8a9e0f6b2d7c4a1e8f5b3d9c0a",
        "6f1e2d3c-4b5a-4968-8776-5a4b3c2d1e0f",
        "NODE_ENV=production",
        "PORT=8080",
        "LOG_LEVEL=debug",
    ] {
        assert!(masked.contains(lookalike), "{lookalike} was masked");
    }
}

#[test]
fn a_key_begun_in_one_message_and_ended_in_a_later_one_leaves_the_text_between() {
    use crate::db::SessionState;
    use crate::model::SessionKind;
    use crate::test_support::{TEST, temp_index, text_at};

    let (_dir, mut index) = temp_index();
    let messages = [
        text_at(
            "10:00:00",
            Author::Person,
            "Its first line is -----BEGIN PRIVATE KEY-----",
        ),
        Message {
            order: 1,
            ..text_at(
                "10:00:05",
                Author::Agent,
                "Right, and its last line is -----END PRIVATE KEY-----",
            )
        },
    ];
    let mut session = Session::new(TEST, "talk-about-keys", SessionKind::Mine);
    session.note_messages(&messages);
    let row = index
        .upsert_session(&session, SessionState::SourcePresent)
        .unwrap();
    index.append_messages(row, &messages).unwrap();
    let markdown = export(&index, &TEST, "talk-about-keys", EVERYTHING).markdown;
    assert!(!markdown.contains(mask::placeholder()), "{markdown}");
    assert!(
        markdown.contains(
            "## You\n\nIts first line is -----BEGIN PRIVATE KEY-----\n\n## Agent\n\n\
             Right, and its last line is -----END PRIVATE KEY-----\n"
        ),
        "{markdown}"
    );
}

#[test]
fn a_copied_message_is_masked() {
    let (_corpus, _data, index) = indexed_corpus();
    let prompt = message_markdown(&index, &CLAUDE, CC_SECRETS, 0)
        .unwrap()
        .unwrap();
    assert!(prompt.starts_with("These leaked in a CI log."), "{prompt}");
    assert!(prompt.contains("DB_PASSWORD=[masked secret]"), "{prompt}");
    assert!(prompt.contains("NODE_ENV=production"), "{prompt}");
    for (format, secret) in planted_secrets() {
        assert!(!prompt.contains(&secret), "{format} is in the copy");
    }
}

#[test]
fn masking_leaves_the_stored_messages_and_the_archive_unchanged() {
    let (_corpus, data, index) = indexed_corpus();
    let archive = crate::archive::Archive::in_data_dir(data.path());
    assert!(archive.has(&CLAUDE, CC_SECRETS), "the session is archived");
    let row = index.session(&CLAUDE, CC_SECRETS).unwrap().unwrap().row_id;
    let stored = index.messages(row).unwrap();
    let archived = crate::test_support::snapshot(archive.root());

    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("secrets.md");
    let exported = export(&index, &CLAUDE, CC_SECRETS, EVERYTHING);
    save(&file, &exported.markdown).unwrap();
    message_markdown(&index, &CLAUDE, CC_SECRETS, 0).unwrap();

    assert_eq!(index.messages(row).unwrap(), stored);
    assert_eq!(crate::test_support::snapshot(archive.root()), archived);
    let kept = serde_json::to_string(&stored).unwrap();
    assert!(kept.contains("DB_PASSWORD=fixture-fake-password-7731"));
    let saved = std::fs::read_to_string(&file).unwrap();
    assert!(!saved.contains("fixture-fake-password-7731"));
}

/// What the panel copy command copies from the message at `order` in the
/// session `id` from `source`, from the part `part`.
fn panel_copied(
    app: &tauri::App<tauri::test::MockRuntime>,
    source: Source,
    id: &str,
    order: u64,
    part: FindPart,
) -> crate::bridge::CommandResult<String> {
    crate::bridge::panel_copy(app.state::<Library>(), source, id.into(), order, part)
}

#[test]
fn the_panel_copies_a_messages_text() {
    let (_corpus, _data, index) = indexed_corpus();
    let app = app_with(index);
    assert_eq!(
        panel_copied(&app, CLAUDE, CC_MAIN, 13, FindPart::Text).unwrap(),
        "Thanks. Keep the old ordering behind a flag for one release."
    );
    assert_eq!(
        panel_copied(&app, CLAUDE, CC_MAIN, 9_999, FindPart::Text)
            .unwrap_err()
            .message,
        "This message is not in the library."
    );
}

#[test]
fn the_panel_copies_a_tool_calls_output_or_its_command() {
    let (_corpus, _data, index) = indexed_corpus();
    let row = index.session(&CODEX, CX_MAIN).unwrap().unwrap().row_id;
    let (order, call) = index
        .messages(row)
        .unwrap()
        .into_iter()
        .find_map(|message| match message.kind {
            MessageKind::ToolCall(call)
                if call.command.is_some()
                    && call
                        .output
                        .as_ref()
                        .is_some_and(|output| !output.text.is_empty()) =>
            {
                Some((message.order, call))
            }
            _ => None,
        })
        .expect("cx-cli-main ran a command with output");
    let app = app_with(index);
    let output = call.output.unwrap().text;
    assert_eq!(
        panel_copied(&app, CODEX, CX_MAIN, order, FindPart::Output).unwrap(),
        mask::mask(&output)
    );
    assert_eq!(
        panel_copied(&app, CODEX, CX_MAIN, order, FindPart::Command).unwrap(),
        mask::mask(call.command.as_deref().unwrap())
    );
}

#[test]
fn what_the_panel_copies_has_its_secrets_masked() {
    let (_corpus, _data, index) = indexed_corpus();
    let app = app_with(index);
    let prompt = panel_copied(&app, CLAUDE, CC_SECRETS, 0, FindPart::Text).unwrap();
    assert!(prompt.starts_with("These leaked in a CI log."), "{prompt}");
    assert!(prompt.contains("DB_PASSWORD=[masked secret]"), "{prompt}");
    assert!(prompt.contains("NODE_ENV=production"), "{prompt}");
    for (format, secret) in planted_secrets() {
        assert!(!prompt.contains(&secret), "{format} is in the copy");
    }
}

#[test]
fn the_panel_copies_each_part_as_the_interface_did() {
    let call = |name: ToolName, edits: Vec<FileEdit>| {
        let mut call = ToolCall::new(
            "call-1",
            name,
            "Bash",
            Some("ls -la"),
            serde_json::json!({ "command": "ls -la" }),
        );
        call.output = Some(ToolOutput::text(ToolStatus::Succeeded, "a\nb"));
        call.edits = edits;
        Message::new(None, Author::Agent, MessageKind::ToolCall(call))
    };
    let edit = FileEdit {
        path: "a.txt".into(),
        change: FileChange::Created,
        hunks: Vec::new(),
    };
    // A call that is not a command: its edits, else its input.
    let with_edit = call(ToolName::Write, vec![edit.clone()]);
    assert_eq!(
        message_text(&with_edit, FindPart::Diff),
        serde_json::to_string_pretty(&[edit]).unwrap()
    );
    assert_eq!(
        message_text(&with_edit, FindPart::Input),
        "{\n  \"command\": \"ls -la\"\n}"
    );
    assert_eq!(message_text(&with_edit, FindPart::Output), "a\nb");
    // A command call: its command, whatever part but its output.
    let command = call(ToolName::Command, Vec::new());
    assert_eq!(message_text(&command, FindPart::Command), "ls -la");
    assert_eq!(message_text(&command, FindPart::Diff), "ls -la");
    let thinking = Message::new(
        None,
        Author::Agent,
        MessageKind::Thinking {
            text: "Hmm.".into(),
        },
    );
    assert_eq!(message_text(&thinking, FindPart::Thinking), "Hmm.");
    // Anything else as the JSON it crosses the bridge as.
    let marker = Message::new(
        None,
        Author::Context,
        MessageKind::Marker(Marker {
            kind: MarkerKind::Compaction,
            text: None,
        }),
    );
    let json = message_text(&marker, FindPart::Summary);
    assert_eq!(json, serde_json::to_string_pretty(&marker.kind).unwrap());
    assert!(json.contains("\"type\": \"marker\""), "{json}");
}
