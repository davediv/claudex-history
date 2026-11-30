//! A synthetic library of Claude Code and Codex sessions of a chosen size,
//! shaped like the author's (D-07, D-12): how big sessions are, how many
//! subagent transcripts they start, how much of them is tool output, how
//! long a line gets, and words that include identifiers and text in
//! languages written without spaces. Everything is synthetic (D-98); a seed
//! makes the same library every time.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::Path;

use chrono::{SecondsFormat, TimeDelta};
use serde_json::{Value, json};

use crate::model::Timestamp;

/// A kilobyte, in bytes.
pub const KB: f64 = 1024.0;
/// A megabyte, in bytes.
pub const MB: f64 = 1024.0 * 1024.0;

/// A session file's size in bytes: its median, 90th percentile and most.
struct Shape {
    median: f64,
    p90: f64,
    max: f64,
}

/// A Claude Code session file (D-07).
const CLAUDE_SESSION: Shape = Shape {
    median: 3.5 * MB,
    p90: 20.0 * MB,
    max: 32.0 * MB,
};

/// A subagent transcript. D-07 gives 1,259 of them beside 103 sessions in
/// 1.8 GB, so about 0.9 MB each on average; the spread is assumed.
const SUBAGENT: Shape = Shape {
    median: 300.0 * KB,
    p90: 2.0 * MB,
    max: 8.0 * MB,
};

/// A Codex rollout, decompressed (D-12).
const CODEX_ROLLOUT: Shape = Shape {
    median: 231.0 * KB,
    p90: 2.5 * MB,
    max: 8.8 * MB,
};

/// A command's output: most are short, a few are long (D-79).
const TOOL_OUTPUT: Shape = Shape {
    median: 1.5 * KB,
    p90: 25.0 * KB,
    max: 120.0 * KB,
};

/// How often a command's output is huge, making the longest lines: 2 MB in
/// Claude Code, which records the output twice on one line, and 1.8 MB in
/// Codex (D-07, D-12).
const HUGE_OUTPUT_CHANCE: f64 = 1.0 / 400.0;

/// Claude Code's share of the library's bytes: 1.8 GB against Codex's
/// 393 MB compressed, about 1.5 GB read (D-07, D-12).
const CLAUDE_SHARE: f64 = 0.55;

/// A small seeded random source (SplitMix64).
pub struct Rng(u64);

impl Rng {
    /// The source that `seed` starts.
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// The next 64 random bits.
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    /// A number in `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// A number in `low..=high`.
    pub fn range(&mut self, low: usize, high: usize) -> usize {
        low + self.below(high - low + 1)
    }

    /// True with the probability `p`.
    pub fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    /// A log-normal size of `shape`, at most its most.
    fn sized(&mut self, shape: &Shape) -> f64 {
        let sigma = (shape.p90 / shape.median).ln() / 1.2816;
        let normal =
            (-2.0 * (1.0 - self.unit()).ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos();
        (shape.median * (sigma * normal).exp()).min(shape.max)
    }

    /// An id shaped like a UUID.
    fn uuid(&mut self) -> String {
        let (a, b) = (self.next(), self.next());
        format!(
            "{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
            a >> 32,
            (a >> 16) & 0xffff,
            a & 0xfff,
            b >> 52,
            b & 0xffff_ffff_ffff
        )
    }
}

/// The words most used in sessions, most used first; the benchmark's
/// queries use them, so they mean the same on a synthetic library and a
/// real one.
pub const COMMON: &[&str] = &[
    "the",
    "to",
    "and",
    "a",
    "of",
    "in",
    "is",
    "it",
    "for",
    "that",
    "this",
    "with",
    "on",
    "be",
    "as",
    "not",
    "file",
    "test",
    "we",
    "error",
    "function",
    "build",
    "run",
    "code",
    "can",
    "now",
    "use",
    "add",
    "fix",
    "check",
    "return",
    "value",
    "type",
    "data",
    "line",
    "path",
    "change",
    "update",
    "new",
    "output",
    "input",
    "result",
    "case",
    "call",
    "make",
    "list",
    "page",
    "query",
    "index",
    "search",
    "session",
    "rank",
    "order",
    "string",
    "number",
    "config",
    "server",
    "client",
    "request",
    "response",
    "component",
    "state",
    "window",
    "event",
    "message",
    "command",
    "module",
    "import",
    "export",
    "default",
    "true",
    "false",
    "null",
    "async",
    "await",
    "promise",
    "array",
    "object",
    "map",
    "key",
    "field",
    "table",
    "column",
    "row",
    "schema",
    "migration",
    "commit",
    "branch",
    "merge",
    "review",
    "deploy",
    "release",
    "version",
    "cache",
    "memory",
    "thread",
    "lock",
    "timeout",
    "retry",
    "parse",
    "format",
    "render",
    "style",
    "layout",
    "button",
    "dialog",
    "settings",
    "theme",
    "folder",
    "project",
    "transcript",
    "archive",
    "subagent",
    "redirect",
    "loop",
    "cargo",
    "bun",
    "vitest",
    "playwright",
    "sqlite",
    "tauri",
    "react",
    "rust",
    "typescript",
];

/// Syllables the rarer words are made of.
const SYLLABLES: &[&str] = &[
    "ka", "lo", "mi", "ra", "tu", "sen", "dor", "vel", "ix", "qua", "ber", "nol", "pha", "zen",
    "tri", "mo", "ga", "lie", "run", "ost", "bel", "cor", "dax", "fen", "gil", "hap", "jor",
    "kesh", "lum", "nar",
];

/// Words of languages written without spaces, run together into sentences.
const UNSPACED: &[&str] = &[
    "検索",
    "結果",
    "の",
    "並び順",
    "を",
    "修正",
    "しました",
    "設定",
    "画面",
    "表示",
    "会話",
    "履歴",
    "索引",
    "が",
    "遅い",
    "搜索",
    "排序",
    "问题",
    "修复",
    "文件",
    "会话",
    "记录",
    "已经",
    "更新",
    "了",
];

/// Picks words with Zipf's law: the n-th most used word is used about 1/n
/// as often as the first.
pub struct Words {
    vocabulary: Vec<String>,
}

impl Words {
    /// The common words, then 20,000 made of syllables.
    pub fn new() -> Self {
        let mut vocabulary: Vec<String> = COMMON.iter().map(|word| (*word).to_owned()).collect();
        'all: for a in SYLLABLES {
            for b in SYLLABLES {
                for c in SYLLABLES {
                    vocabulary.push(format!("{a}{b}{c}"));
                    if vocabulary.len() >= 20_000 {
                        break 'all;
                    }
                }
            }
        }
        Self { vocabulary }
    }

    fn word(&self, rng: &mut Rng) -> &str {
        let n = self.vocabulary.len() as f64;
        let rank = (n.powf(rng.unit()) as usize).saturating_sub(1);
        &self.vocabulary[rank.min(self.vocabulary.len() - 1)]
    }

    /// A rare word, for identifiers.
    fn rare(&self, rng: &mut Rng) -> &str {
        &self.vocabulary[COMMON.len() + rng.below(self.vocabulary.len() - COMMON.len())]
    }

    /// An identifier in camelCase, PascalCase or snake_case.
    fn identifier(&self, rng: &mut Rng, into: &mut String) {
        let parts = rng.range(2, 3);
        let style = rng.below(3);
        for at in 0..parts {
            let word = if rng.chance(0.5) {
                self.word(rng)
            } else {
                self.rare(rng)
            };
            if style == 2 {
                if at > 0 {
                    into.push('_');
                }
                into.push_str(word);
            } else if at == 0 && style == 0 {
                into.push_str(word);
            } else {
                let mut chars = word.chars();
                if let Some(first) = chars.next() {
                    into.extend(first.to_uppercase());
                    into.push_str(chars.as_str());
                }
            }
        }
    }

    /// A sentence in a language written without spaces.
    fn unspaced(&self, rng: &mut Rng, into: &mut String) {
        for _ in 0..rng.range(4, 9) {
            into.push_str(UNSPACED[rng.below(UNSPACED.len())]);
        }
        into.push('。');
    }

    /// About `bytes` of prose: sentences of words, with an identifier now
    /// and then, and now and then a sentence written without spaces.
    pub fn prose(&self, rng: &mut Rng, bytes: usize) -> String {
        let mut text = String::with_capacity(bytes + 64);
        while text.len() < bytes {
            if !text.is_empty() {
                text.push_str(if rng.chance(0.15) { "\n\n" } else { " " });
            }
            if rng.chance(0.02) {
                self.unspaced(rng, &mut text);
                continue;
            }
            let words = rng.range(5, 18);
            for at in 0..words {
                if at > 0 {
                    text.push(' ');
                }
                if rng.chance(0.03) {
                    text.push('`');
                    self.identifier(rng, &mut text);
                    text.push('`');
                } else if at == 0 {
                    let word = self.word(rng);
                    let mut chars = word.chars();
                    if let Some(first) = chars.next() {
                        text.extend(first.to_uppercase());
                        text.push_str(chars.as_str());
                    }
                } else {
                    text.push_str(self.word(rng));
                }
            }
            text.push('.');
        }
        text
    }

    /// Prose of between `low` and `high` bytes.
    pub fn prose_between(&self, rng: &mut Rng, low: usize, high: usize) -> String {
        let bytes = rng.range(low, high);
        self.prose(rng, bytes)
    }

    /// About `bytes` of command output: lines of paths, test results,
    /// assignments and errors.
    pub fn output(&self, rng: &mut Rng, bytes: usize) -> String {
        let mut text = String::with_capacity(bytes + 160);
        while text.len() < bytes {
            match rng.below(5) {
                0 => {
                    text.push_str("src/");
                    text.push_str(self.word(rng));
                    text.push('/');
                    self.identifier(rng, &mut text);
                    text.push_str(&format!(".ts:{}: ", rng.range(1, 900)));
                    for _ in 0..rng.range(3, 10) {
                        text.push_str(self.word(rng));
                        text.push(' ');
                    }
                }
                1 => {
                    text.push_str(if rng.chance(0.9) { "  ✓ " } else { "  ✗ " });
                    for _ in 0..rng.range(2, 6) {
                        text.push_str(self.word(rng));
                        text.push(' ');
                    }
                    text.push_str(&format!("({} ms)", rng.range(1, 400)));
                }
                2 => {
                    self.identifier(rng, &mut text);
                    text.push_str(&format!(" = {}", rng.next() % 100_000));
                }
                3 => {
                    text.push_str(&format!("error[E0{:03}]: ", rng.range(1, 799)));
                    for _ in 0..rng.range(4, 12) {
                        text.push_str(self.word(rng));
                        text.push(' ');
                    }
                }
                _ => {
                    for _ in 0..rng.range(6, 16) {
                        text.push_str(self.word(rng));
                        text.push(' ');
                    }
                }
            }
            text.push('\n');
        }
        text
    }
}

/// What a generated library holds.
#[derive(Debug, Default, Clone, Copy)]
pub struct Generated {
    /// Claude Code sessions, not counting subagent transcripts.
    pub claude_sessions: u64,
    /// Subagent transcripts, beside the sessions that started them.
    pub subagents: u64,
    /// Codex rollouts.
    pub codex_rollouts: u64,
    /// The bytes a reader reads: Codex rollouts decompressed.
    pub bytes_read: u64,
    /// The bytes on disk: Codex rollouts compressed.
    pub bytes_on_disk: u64,
    /// The longest line written, in bytes.
    pub longest_line: u64,
    /// Bytes of tool output among the bytes read, counted once per copy.
    pub tool_output: u64,
}

impl Generated {
    /// Counts `other` in with what this one holds.
    pub fn add(&mut self, other: &Self) {
        self.claude_sessions += other.claude_sessions;
        self.subagents += other.subagents;
        self.codex_rollouts += other.codex_rollouts;
        self.bytes_read += other.bytes_read;
        self.bytes_on_disk += other.bytes_on_disk;
        self.longest_line = self.longest_line.max(other.longest_line);
        self.tool_output += other.tool_output;
    }
}

/// The id of the 30 MB transcript the first part of a library holds, for
/// NFR-03.
pub const LARGE_SESSION: &str = "c1a0de30-0000-4000-8000-000000000030";

/// The size of that transcript.
pub const LARGE_SESSION_BYTES: f64 = 30.0 * MB;

/// Writes about `bytes` of sessions under `root`, into a Claude Code store
/// at `root/claude` and a Codex store at `root/codex`, from `seed`. With
/// `large`, the first session is the 30 MB transcript.
pub fn generate(root: &Path, bytes: u64, seed: u64, large: bool) -> Generated {
    let words = Words::new();
    let mut rng = Rng::new(seed);
    let mut made = Generated::default();
    let projects: Vec<String> = (0..80)
        .map(|_| format!("{}-{}", words.rare(&mut rng), words.word(&mut rng)))
        .collect();
    let claude_bytes = (bytes as f64 * CLAUDE_SHARE) as u64;
    let mut first = large;
    while made.bytes_read < claude_bytes {
        let project = &projects[zipf(&mut rng, projects.len())];
        let size = if first {
            LARGE_SESSION_BYTES
        } else {
            rng.sized(&CLAUDE_SESSION)
        };
        let id = if first {
            LARGE_SESSION.to_owned()
        } else {
            rng.uuid()
        };
        first = false;
        let session = claude_session(&mut rng, &words, &root.join("claude"), project, &id, size);
        made.add(&session);
    }
    while made.bytes_read < bytes {
        let project = &projects[zipf(&mut rng, projects.len())];
        let size = rng.sized(&CODEX_ROLLOUT);
        made.add(&codex_rollout(
            &mut rng,
            &words,
            &root.join("codex"),
            project,
            size,
        ));
    }
    made
}

/// A rank in `0..n` with Zipf's law.
fn zipf(rng: &mut Rng, n: usize) -> usize {
    ((n as f64).powf(rng.unit()) as usize)
        .saturating_sub(1)
        .min(n - 1)
}

/// A moment between `from` and 2026-11-28.
fn moment(rng: &mut Rng, from: &str) -> Timestamp {
    let start: Timestamp = from.parse().expect("a valid time");
    let end: Timestamp = "2026-11-28T00:00:00Z".parse().expect("a valid time");
    let span = (end - start).num_seconds();
    start + TimeDelta::seconds((rng.next() % span as u64) as i64)
}

fn stamp(time: Timestamp) -> String {
    time.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// A file of JSON lines, counting what it writes.
struct Lines<W: Write> {
    out: W,
    made: Generated,
}

impl<W: Write> Lines<W> {
    fn write(&mut self, line: &Value) {
        let mut text = line.to_string();
        text.push('\n');
        self.out
            .write_all(text.as_bytes())
            .expect("write a session line");
        self.made.bytes_read += text.len() as u64;
        self.made.longest_line = self.made.longest_line.max(text.len() as u64);
    }
}

/// A command's output: usually of [`TOOL_OUTPUT`], now and then huge, up to
/// `huge` bytes.
fn command_output(rng: &mut Rng, words: &Words, huge: f64) -> String {
    let bytes = if rng.chance(HUGE_OUTPUT_CHANCE) {
        (200.0 * KB + rng.unit() * (huge - 200.0 * KB)) as usize
    } else {
        rng.sized(&TOOL_OUTPUT) as usize
    };
    words.output(rng, bytes)
}

/// Writes one Claude Code session of about `size` bytes, with its subagent
/// transcripts, in `project` under the store at `store`.
fn claude_session(
    rng: &mut Rng,
    words: &Words,
    store: &Path,
    project: &str,
    id: &str,
    size: f64,
) -> Generated {
    let cwd = format!("/Users/bench/code/{project}");
    let folder = store.join("projects").join(cwd.replace(['/', '.'], "-"));
    fs::create_dir_all(&folder).expect("create the project folder");
    let branch = if rng.chance(0.6) {
        "main".to_owned()
    } else {
        format!("feature/{}", words.rare(rng))
    };
    let start = moment(rng, "2026-08-22T00:00:00Z");
    let subagents = if size >= LARGE_SESSION_BYTES {
        0
    } else {
        rng.below(25)
    };
    let file = File::create(folder.join(format!("{id}.jsonl"))).expect("create the session");
    let mut lines = Lines {
        out: BufWriter::new(file),
        made: Generated::default(),
    };
    let mut turn = 0;
    let mut clock = start;
    let mut parent: Option<String> = None;
    let mut spawned = 0;
    let mut made = Generated {
        claude_sessions: 1,
        ..Generated::default()
    };
    while (lines.made.bytes_read as f64) < size {
        let spawn = (spawned < subagents).then(|| {
            spawned += 1;
            format!("a{:016x}", rng.next())
        });
        claude_turn(
            rng,
            words,
            &mut lines,
            ClaudeTurn {
                session: id,
                cwd: &cwd,
                branch: &branch,
                agent: None,
                turn,
            },
            &mut clock,
            &mut parent,
            spawn.as_deref(),
        );
        if let Some(agent) = spawn {
            let size = rng.sized(&SUBAGENT);
            made.add(&subagent(
                rng,
                words,
                &folder,
                ClaudeTurn {
                    session: id,
                    cwd: &cwd,
                    branch: &branch,
                    agent: Some(&agent),
                    turn,
                },
                clock,
                size,
            ));
        }
        turn += 1;
    }
    lines.out.flush().expect("write the session");
    made.bytes_read += lines.made.bytes_read;
    made.bytes_on_disk += lines.made.bytes_read;
    made.longest_line = made.longest_line.max(lines.made.longest_line);
    made.tool_output += lines.made.tool_output;
    made
}

/// Who writes a Claude Code turn.
#[derive(Clone, Copy)]
struct ClaudeTurn<'a> {
    session: &'a str,
    cwd: &'a str,
    branch: &'a str,
    /// The subagent writing it, if one is.
    agent: Option<&'a str>,
    turn: usize,
}

/// Writes one turn: a prompt, thinking, one to four commands and their
/// output (recorded twice, as Claude Code does), a reply, and plumbing that
/// holds no message, about a third of the bytes (D-08). With `spawn`, one
/// command starts that subagent.
fn claude_turn<W: Write>(
    rng: &mut Rng,
    words: &Words,
    lines: &mut Lines<W>,
    who: ClaudeTurn<'_>,
    clock: &mut Timestamp,
    parent: &mut Option<String>,
    spawn: Option<&str>,
) {
    let before = lines.made.bytes_read;
    let mut record = |rng: &mut Rng, kind: &str, fields: Value| {
        *clock += TimeDelta::seconds(rng.range(1, 40) as i64);
        let uuid = rng.uuid();
        let mut line = json!({
            "parentUuid": parent.replace(uuid.clone()),
            "isSidechain": who.agent.is_some(),
            "userType": "external",
            "cwd": who.cwd,
            "sessionId": who.session,
            "version": "2.1.332",
            "gitBranch": who.branch,
            "entrypoint": "cli",
            "type": kind,
            "uuid": uuid,
            "timestamp": stamp(*clock),
        });
        if let Some(agent) = who.agent {
            line["agentId"] = json!(agent);
        }
        if let (Some(line), Value::Object(fields)) = (line.as_object_mut(), fields) {
            line.extend(fields);
        }
        line
    };
    let model = if who.agent.is_some() {
        "claude-haiku-4-5-20251001"
    } else if who.turn.is_multiple_of(3) {
        "claude-sonnet-4-5-20250929"
    } else {
        "claude-opus-4-5-20251101"
    };
    let usage = json!({
        "input_tokens": 4,
        "cache_creation_input_tokens": 200,
        "cache_read_input_tokens": 9000,
        "output_tokens": 300,
    });
    let assistant = |rng: &mut Rng, content: Value, stop: &str| {
        json!({
            "message": {
                "id": format!("msg_{:024x}", rng.next()),
                "type": "message",
                "role": "assistant",
                "model": model,
                "content": [content],
                "stop_reason": stop,
                "usage": usage,
            },
            "requestId": format!("req_{:024x}", rng.next()),
        })
    };

    let prompt = words.prose_between(rng, 60, 1_500);
    let line = record(
        rng,
        "user",
        json!({ "message": { "role": "user", "content": prompt } }),
    );
    lines.write(&line);
    let thinking = words.prose_between(rng, 200, 3_000);
    let fields = assistant(
        rng,
        json!({ "type": "thinking", "thinking": thinking, "signature": "U1lOVEhFVElD" }),
        "tool_use",
    );
    let line = record(rng, "assistant", fields);
    lines.write(&line);

    let calls = rng.range(1, 4);
    for call in 0..calls {
        let id = format!("toolu_01{:022x}", rng.next());
        let (input, output, name) = match spawn {
            Some(agent) if call == 0 => (
                json!({ "description": words.prose(rng, 40), "prompt": words.prose(rng, 300), "subagent_type": "general-purpose" }),
                format!("Subagent {agent} finished. {}", words.prose(rng, 400)),
                "Agent",
            ),
            _ => {
                let mut command = format!("{} ", COMMON[rng.below(COMMON.len())]);
                words.identifier(rng, &mut command);
                (
                    json!({ "command": command, "description": words.prose(rng, 40) }),
                    command_output(rng, words, 0.95 * MB),
                    "Bash",
                )
            }
        };
        let fields = assistant(
            rng,
            json!({ "type": "tool_use", "id": id, "name": name, "input": input }),
            "tool_use",
        );
        let line = record(rng, "assistant", fields);
        lines.write(&line);
        lines.made.tool_output += 2 * output.len() as u64;
        let line = record(
            rng,
            "user",
            json!({
                "message": { "role": "user", "content": [{ "tool_use_id": id, "type": "tool_result", "content": output, "is_error": false }] },
                "toolUseResult": { "stdout": output, "stderr": "", "interrupted": false, "isImage": false },
            }),
        );
        lines.write(&line);
    }
    let reply = words.prose_between(rng, 100, 2_500);
    let fields = assistant(rng, json!({ "type": "text", "text": reply }), "end_turn");
    let line = record(rng, "assistant", fields);
    lines.write(&line);

    // Plumbing: about half as much again as the conversation.
    let conversation = (lines.made.bytes_read - before) as usize;
    let backup = words.output(rng, conversation / 2);
    lines.write(&json!({
        "type": "file-history-snapshot",
        "messageId": rng.uuid(),
        "snapshot": { "trackedFileBackups": { "notes.md": { "backupFileName": backup, "version": who.turn } } },
        "isSnapshotUpdate": false,
    }));
}

/// Writes the transcript of the subagent `who.agent` in `folder`, beside
/// its session's file, and its `.meta.json`.
fn subagent(
    rng: &mut Rng,
    words: &Words,
    folder: &Path,
    who: ClaudeTurn<'_>,
    start: Timestamp,
    size: f64,
) -> Generated {
    let agent = who.agent.expect("a subagent");
    let dir = folder.join(who.session).join("subagents");
    fs::create_dir_all(&dir).expect("create the subagents folder");
    fs::write(
        dir.join(format!("agent-{agent}.meta.json")),
        json!({ "agentType": "general-purpose", "description": words.prose(rng, 40), "finished": true })
            .to_string(),
    )
    .expect("write the subagent's meta");
    let file = File::create(dir.join(format!("agent-{agent}.jsonl"))).expect("create the subagent");
    let mut lines = Lines {
        out: BufWriter::new(file),
        made: Generated::default(),
    };
    let (mut clock, mut parent, mut turn) = (start, None, 0);
    while (lines.made.bytes_read as f64) < size {
        claude_turn(
            rng,
            words,
            &mut lines,
            ClaudeTurn { turn, ..who },
            &mut clock,
            &mut parent,
            None,
        );
        turn += 1;
    }
    lines.out.flush().expect("write the subagent");
    Generated {
        subagents: 1,
        bytes_on_disk: lines.made.bytes_read,
        ..lines.made
    }
}

/// Writes one zstd-compressed Codex rollout of about `size` bytes read, in
/// `project`, under the store at `store`. Most were not started by a person
/// (D-15).
fn codex_rollout(
    rng: &mut Rng,
    words: &Words,
    store: &Path,
    project: &str,
    size: f64,
) -> Generated {
    let id = format!(
        "019a{:04x}-{:04x}-7{:03x}-8{:03x}-{:012x}",
        rng.next() & 0xffff,
        rng.next() & 0xffff,
        rng.next() & 0xfff,
        rng.next() & 0xfff,
        rng.next() & 0xffff_ffff_ffff
    );
    let start = moment(rng, "2025-09-01T00:00:00Z");
    let folder = store
        .join("sessions")
        .join(start.format("%Y/%m/%d").to_string());
    fs::create_dir_all(&folder).expect("create the day's folder");
    let path = folder.join(format!(
        "rollout-{}-{id}.jsonl.zst",
        start.format("%Y-%m-%dT%H-%M-%S")
    ));
    let file = File::create(&path).expect("create the rollout");
    let encoder = zstd::Encoder::new(BufWriter::new(file), 3).expect("compress the rollout");
    let mut lines = Lines {
        out: encoder,
        made: Generated::default(),
    };
    let cwd = format!("/Users/bench/code/{project}");
    let source = if rng.chance(0.3) { "cli" } else { "exec" };
    let (mut clock, mut ordinal) = (start, 0_u64);
    let mut record = |rng: &mut Rng, kind: &str, payload: Value| {
        clock += TimeDelta::seconds(rng.range(1, 30) as i64);
        ordinal += 1;
        json!({ "timestamp": stamp(clock), "type": kind, "payload": payload, "ordinal": ordinal - 1 })
    };
    let branch = if rng.chance(0.6) {
        "main".to_owned()
    } else {
        format!("feature/{}", words.rare(rng))
    };
    let commit = format!("{:040x}", u128::from(rng.next()));
    let meta = record(
        rng,
        "session_meta",
        json!({
            "id": id,
            "timestamp": stamp(start),
            "cwd": cwd,
            "originator": if source == "cli" { "codex_cli_rs" } else { "codex_exec" },
            "cli_version": "0.172.0",
            "source": source,
            "model_provider": "openai",
            "git": { "branch": branch, "commit_hash": commit },
        }),
    );
    lines.write(&meta);
    while (lines.made.bytes_read as f64) < size {
        let turn = format!("{:032x}", u128::from(rng.next()));
        let line = record(
            rng,
            "event_msg",
            json!({ "type": "task_started", "turn_id": turn }),
        );
        lines.write(&line);
        let prompt = words.prose_between(rng, 60, 1_500);
        let line = record(
            rng,
            "response_item",
            json!({ "type": "message", "role": "user", "content": [{ "type": "input_text", "text": prompt }] }),
        );
        lines.write(&line);
        let line = record(
            rng,
            "event_msg",
            json!({ "type": "user_message", "message": prompt, "images": [] }),
        );
        lines.write(&line);
        let reasoning = words.prose_between(rng, 100, 1_500);
        let line = record(
            rng,
            "response_item",
            json!({ "type": "reasoning", "summary": [{ "type": "summary_text", "text": reasoning }], "content": null }),
        );
        lines.write(&line);
        for _ in 0..rng.range(1, 5) {
            let call = format!("call_{:024x}", rng.next());
            let mut command = format!("{} ", COMMON[rng.below(COMMON.len())]);
            words.identifier(rng, &mut command);
            let arguments = json!({ "cmd": command, "workdir": cwd }).to_string();
            let line = record(
                rng,
                "response_item",
                json!({ "type": "function_call", "name": "exec_command", "arguments": arguments, "call_id": call }),
            );
            lines.write(&line);
            let output = command_output(rng, words, 1.75 * MB);
            lines.made.tool_output += output.len() as u64;
            let line = record(
                rng,
                "response_item",
                json!({ "type": "function_call_output", "call_id": call, "output": format!("Process exited with code 0\nOutput:\n{output}") }),
            );
            lines.write(&line);
        }
        let reply = words.prose_between(rng, 100, 2_500);
        let line = record(
            rng,
            "response_item",
            json!({ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": reply }] }),
        );
        lines.write(&line);
        let line = record(
            rng,
            "event_msg",
            json!({ "type": "agent_message", "message": reply }),
        );
        lines.write(&line);
        let line = record(
            rng,
            "event_msg",
            json!({ "type": "token_count", "info": { "total_token_usage": { "input_tokens": 12000, "cached_input_tokens": 9000, "output_tokens": 400, "reasoning_output_tokens": 100, "total_tokens": 12400 } } }),
        );
        lines.write(&line);
        let line = record(
            rng,
            "event_msg",
            json!({ "type": "task_complete", "turn_id": turn }),
        );
        lines.write(&line);
    }
    let made = lines.made;
    lines
        .out
        .finish()
        .and_then(|mut out| out.flush())
        .expect("finish the rollout");
    Generated {
        codex_rollouts: 1,
        bytes_on_disk: fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0),
        ..made
    }
}
